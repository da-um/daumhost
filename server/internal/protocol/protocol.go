package protocol

import (
	"bufio"
	"bytes"
	"compress/gzip"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"strings"
)

const (
	Version       = 2
	Header        = "x-daumhost"
	MaxUploadSize = 48 * 1024 * 1024
	MaxClipSize   = 20 * 1024 * 1024
)

var DefaultPorts = []int{7700, 7701, 7702, 7703, 7704, 7705, 7706, 7707, 7708, 7709}

type RunningJobSummary struct {
	ID        uint64   `json:"id"`
	Kind      string   `json:"kind"`
	Workspace string   `json:"workspace,omitempty"`
	Preset    string   `json:"preset,omitempty"`
	Args      []string `json:"args,omitempty"`
	Command   string   `json:"command,omitempty"`
}

type PresetOffer struct {
	Description string   `json:"description"`
	Args        []string `json:"args"`
	Upload      []string `json:"upload"`
	Timeout     *uint64  `json:"timeout,omitempty"`
}

type WorkspaceOffer struct {
	Name     string                 `json:"name"`
	Path     string                 `json:"path"`
	Error    string                 `json:"error,omitempty"`
	Missing  []string               `json:"missing"`
	Parallel int                    `json:"parallel"`
	Presets  map[string]PresetOffer `json:"presets"`
}

type HelloResponse struct {
	Service    string              `json:"service"`
	Protocol   int                 `json:"protocol"`
	Features   []string            `json:"features"`
	Platform   string              `json:"platform"`
	DeviceID   string              `json:"device_id,omitempty"`
	Accepting  bool                `json:"accepting"`
	Limit      int                 `json:"limit"`
	Running    []RunningJobSummary `json:"running"`
	Queued     int                 `json:"queued"`
	Shell      string              `json:"shell"`
	Manage     string              `json:"manage"`
	Clipboard  bool                `json:"clipboard"`
	Workspaces []WorkspaceOffer    `json:"workspaces"`
}

func (h *HelloResponse) HasFeature(f string) bool {
	for _, x := range h.Features {
		if x == f {
			return true
		}
	}
	return false
}

type StreamEvent struct {
	Event string          `json:"event"`
	Ahead int             `json:"ahead,omitempty"`
	Reply json.RawMessage `json:"reply,omitempty"`
}

type JobReply struct {
	OK    bool              `json:"ok"`
	Code  *int              `json:"code"`
	Log   string            `json:"log"`
	Files map[string]string `json:"files"`
}

type WorkspaceChangeSummary struct {
	Name    string   `json:"name"`
	Path    string   `json:"path"`
	Error   string   `json:"error,omitempty"`
	Missing []string `json:"missing"`
	Presets []string `json:"presets"`
}

type WorkspaceChangeReply struct {
	OK        bool                    `json:"ok"`
	Action    string                  `json:"action,omitempty"`
	Workspace *WorkspaceChangeSummary `json:"workspace"`
	Imported  []string                `json:"imported,omitempty"`
	Created   *string                 `json:"created"`
	Error     string                  `json:"error,omitempty"`
}

type FolderEntry struct {
	Name     string `json:"name"`
	Type     string `json:"type"`
	Size     *int64 `json:"size"`
	Modified *int64 `json:"modified"`
}

type BrowseReply struct {
	OK      bool          `json:"ok"`
	Path    *string       `json:"path"`
	Entries []FolderEntry `json:"entries"`
	More    int           `json:"more"`
	Error   string        `json:"error,omitempty"`
}

type ClipSetReply struct {
	OK    bool   `json:"ok"`
	Type  string `json:"type,omitempty"`
	Size  int    `json:"size,omitempty"`
	Error string `json:"error,omitempty"`
}

type PowerReply struct {
	OK     bool   `json:"ok"`
	Action string `json:"action,omitempty"`
	Idle   int64  `json:"idle,omitempty"`
	In     int64  `json:"in,omitempty"`
	Error  string `json:"error,omitempty"`
}

// GzipJSON marshals v to JSON and compresses it with gzip.
func GzipJSON(v any) ([]byte, error) {
	raw, err := json.Marshal(v)
	if err != nil {
		return nil, err
	}
	var buf bytes.Buffer
	zw := gzip.NewWriter(&buf)
	if _, err := zw.Write(raw); err != nil {
		return nil, err
	}
	if err := zw.Close(); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
}

// ReadStream parses an NDJSON (optionally gzip-compressed, including multistream gzip) or single JSON response.
func ReadStream(resp *http.Response, onStep func(StreamEvent)) (json.RawMessage, error) {
	var r io.Reader = resp.Body
	if strings.EqualFold(resp.Header.Get("Content-Encoding"), "gzip") {
		gz, err := gzip.NewReader(resp.Body)
		if err != nil {
			return nil, err
		}
		defer gz.Close()
		gz.Multistream(true)
		r = gz
	}

	ct := resp.Header.Get("Content-Type")
	if !strings.Contains(ct, "ndjson") {
		all, err := io.ReadAll(r)
		if err != nil {
			return nil, err
		}
		return json.RawMessage(all), nil
	}

	br := bufio.NewReaderSize(r, 64*1024)
	var finalReply json.RawMessage
	for {
		line, err := br.ReadBytes('\n')
		if len(bytes.TrimSpace(line)) > 0 {
			var ev StreamEvent
			if jerr := json.Unmarshal(line, &ev); jerr != nil {
				return nil, fmt.Errorf("invalid stream event: %w", jerr)
			}
			if ev.Event == "done" {
				finalReply = ev.Reply
			} else if onStep != nil {
				onStep(ev)
			}
		}
		if err == io.EOF {
			break
		}
		if err != nil {
			return nil, err
		}
	}
	if len(finalReply) == 0 {
		return nil, fmt.Errorf("the worker stopped answering before the end")
	}
	return finalReply, nil
}
