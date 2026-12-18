use crate::error::{CoreError, CoreResult};
use crate::protocol::{RunningJobSummary, MAX_QUEUE_LEN};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, oneshot, watch};

struct QueuedJob {
    id: u64,
    lane: Option<String>,
    lane_room: usize,
    summary: RunningJobSummary,
    last_ahead: Option<usize>,
    on_ahead: mpsc::UnboundedSender<usize>,
    tx: oneshot::Sender<CoreResult<()>>,
}

struct SchedulerState {
    next_id: u64,
    limit: usize,
    accepting: bool,
    running: HashMap<u64, (Option<String>, RunningJobSummary)>,
    queue: VecDeque<QueuedJob>,
}

/// Manages concurrent job execution across global limit + per-workspace `parallel` lanes.
#[derive(Clone)]
pub struct JobScheduler {
    state: Arc<Mutex<SchedulerState>>,
}

pub struct JobPermit {
    pub id: u64,
    scheduler: JobScheduler,
}

impl Drop for JobPermit {
    fn drop(&mut self) {
        self.scheduler.finish(self.id);
    }
}

impl JobScheduler {
    pub fn new(limit: usize) -> Self {
        Self {
            state: Arc::new(Mutex::new(SchedulerState {
                next_id: 1,
                limit: limit.clamp(1, 16),
                accepting: true,
                running: HashMap::new(),
                queue: VecDeque::new(),
            })),
        }
    }

    pub fn next_job_id(&self) -> u64 {
        let mut st = self.state.lock().unwrap();
        let id = st.next_id;
        st.next_id += 1;
        id
    }

    pub fn set_limit(&self, limit: usize) {
        let mut st = self.state.lock().unwrap();
        st.limit = limit.clamp(1, 16);
        Self::dispatch_locked(&mut st);
    }

    pub fn set_accepting(&self, accepting: bool) {
        let mut st = self.state.lock().unwrap();
        st.accepting = accepting;
        Self::dispatch_locked(&mut st);
    }

    pub fn snapshot(&self) -> (usize, Vec<RunningJobSummary>, usize, bool) {
        let st = self.state.lock().unwrap();
        let running = st.running.values().map(|(_, s)| s.clone()).collect();
        (st.limit, running, st.queue.len(), st.accepting)
    }

    pub fn is_busy(&self) -> bool {
        let st = self.state.lock().unwrap();
        !st.running.is_empty() || !st.queue.is_empty()
    }

    fn dispatch_locked(st: &mut SchedulerState) {
        let mut i = 0;
        while i < st.queue.len() {
            if !st.accepting {
                let job = st.queue.remove(i).unwrap();
                let _ = job.tx.send(Err(CoreError::Paused("daumhost paused".into())));
                continue;
            }
            let can_run = if st.running.len() < st.limit {
                match &st.queue[i].lane {
                    None => true,
                    Some(lane) => {
                        let in_lane = st
                            .running
                            .values()
                            .filter(|(l, _)| l.as_deref() == Some(lane.as_str()))
                            .count();
                        in_lane < st.queue[i].lane_room
                    }
                }
            } else {
                false
            };
            if can_run {
                let job = st.queue.remove(i).unwrap();
                st.running.insert(job.id, (job.lane, job.summary));
                let _ = job.tx.send(Ok(()));
            } else {
                i += 1;
            }
        }
        for (ahead, entry) in st.queue.iter_mut().enumerate() {
            if entry.last_ahead != Some(ahead) {
                entry.last_ahead = Some(ahead);
                let _ = entry.on_ahead.send(ahead);
            }
        }
    }

    fn finish(&self, id: u64) {
        let mut st = self.state.lock().unwrap();
        if st.running.remove(&id).is_some() {
            Self::dispatch_locked(&mut st);
        }
    }

    pub async fn acquire(
        &self,
        id: u64,
        lane: Option<String>,
        lane_room: usize,
        summary: RunningJobSummary,
        on_ahead: mpsc::UnboundedSender<usize>,
        mut cancel: watch::Receiver<bool>,
    ) -> CoreResult<JobPermit> {
        let rx = {
            let mut st = self.state.lock().unwrap();
            if !st.accepting {
                return Err(CoreError::Paused("daumhost paused".into()));
            }
            if st.queue.len() >= MAX_QUEUE_LEN {
                return Err(CoreError::QueueFull("queue full".into()));
            }
            let (tx, rx) = oneshot::channel();
            st.queue.push_back(QueuedJob {
                id,
                lane,
                lane_room: lane_room.max(1),
                summary,
                last_ahead: None,
                on_ahead,
                tx,
            });
            Self::dispatch_locked(&mut st);
            rx
        };

        tokio::select! {
            res = rx => {
                match res {
                    Ok(Ok(())) => Ok(JobPermit { id, scheduler: self.clone() }),
                    Ok(Err(e)) => Err(e),
                    Err(_) => Err(CoreError::Internal("scheduler cancelled".into())),
                }
            }
            _ = async {
                while !*cancel.borrow() {
                    if cancel.changed().await.is_err() {
                        break;
                    }
                }
            } => {
                let mut st = self.state.lock().unwrap();
                if let Some(pos) = st.queue.iter().position(|e| e.id == id) {
                    st.queue.remove(pos);
                    Self::dispatch_locked(&mut st);
                }
                Err(CoreError::Denied("cancelled while queued: the server disconnected".into()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_scheduler_lanes_and_limit() {
        let sched = JobScheduler::new(2);
        let (_ctx, crx) = watch::channel(false);
        let (tx1, _rx1) = mpsc::unbounded_channel();
        let p1 = sched
            .acquire(
                1,
                Some("ws1".into()),
                1,
                RunningJobSummary {
                    id: 1,
                    kind: "preset".into(),
                    workspace: Some("ws1".into()),
                    preset: Some("build".into()),
                    args: Some(vec![]),
                    command: None,
                },
                tx1,
                crx.clone(),
            )
            .await
            .unwrap();

        let (tx2, mut rx2) = mpsc::unbounded_channel();
        let sched2 = sched.clone();
        let h2 = tokio::spawn(async move {
            sched2
                .acquire(
                    2,
                    Some("ws1".into()),
                    1,
                    RunningJobSummary {
                        id: 2,
                        kind: "preset".into(),
                        workspace: Some("ws1".into()),
                        preset: Some("build".into()),
                        args: Some(vec![]),
                        command: None,
                    },
                    tx2,
                    crx,
                )
                .await
        });
        assert_eq!(rx2.recv().await, Some(0));
        drop(p1);
        let p2 = h2.await.unwrap().unwrap();
        assert_eq!(p2.id, 2);
    }
}
