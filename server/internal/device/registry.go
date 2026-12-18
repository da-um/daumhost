package device

import (
	"sync"
	"time"
)

// Endpoint describes how to reach a connected Daumhost device, decoupled from SSH.
type Endpoint struct {
	DeviceID  string
	BaseURL   string
	Port      int
	Transport string // "loopback-tunnel", "relay", "direct", "daumsg"
	UpdatedAt time.Time
}

// Registry tracks active device endpoints for single-device default and future multi-device routing.
type Registry struct {
	mu      sync.RWMutex
	devices map[string]Endpoint
}

func NewRegistry() *Registry {
	return &Registry{devices: make(map[string]Endpoint)}
}

func (r *Registry) Upsert(ep Endpoint) {
	r.mu.Lock()
	defer r.mu.Unlock()
	ep.UpdatedAt = time.Now()
	r.devices[ep.DeviceID] = ep
}

func (r *Registry) Get(deviceID string) (Endpoint, bool) {
	r.mu.RLock()
	defer r.mu.RUnlock()
	ep, ok := r.devices[deviceID]
	return ep, ok
}

func (r *Registry) List() []Endpoint {
	r.mu.RLock()
	defer r.mu.RUnlock()
	out := make([]Endpoint, 0, len(r.devices))
	for _, ep := range r.devices {
		out = append(out, ep)
	}
	return out
}
