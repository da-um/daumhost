package cli

import (
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
)

func SafeRel(p string) bool {
	if len(p) == 0 || len(p) >= 1024 {
		return false
	}
	if strings.ContainsAny(p, "\\:\x00*?\"<>|") {
		return false
	}
	for _, seg := range strings.Split(p, "/") {
		if seg == "" || seg == "." || seg == ".." {
			return false
		}
	}
	return true
}

func GlobToRegex(glob string) (*regexp.Regexp, error) {
	var b strings.Builder
	b.WriteByte('^')
	runes := []rune(glob)
	for i := 0; i < len(runes); i++ {
		c := runes[i]
		if c == '*' && i+1 < len(runes) && runes[i+1] == '*' {
			b.WriteString(".*")
			i++
		} else if c == '*' {
			b.WriteString("[^/]*")
		} else if c == '?' {
			b.WriteString("[^/]")
		} else {
			b.WriteString(regexp.QuoteMeta(string(c)))
		}
	}
	b.WriteByte('$')
	return regexp.Compile(b.String())
}

// Gather collects relative POSIX paths under root matching any of the globs.
func Gather(root string, globs []string) ([]string, error) {
	found := make(map[string]struct{})
	for _, g := range globs {
		parts := strings.Split(g, "/")
		var fixed []string
		for _, part := range parts {
			if strings.ContainsAny(part, "*?") {
				break
			}
			fixed = append(fixed, part)
		}
		base := filepath.Join(append([]string{root}, fixed...)...)
		info, err := os.Stat(base)
		if err != nil {
			continue
		}
		if len(fixed) == len(parts) {
			if !info.IsDir() {
				found[g] = struct{}{}
			}
			continue
		}
		re, err := GlobToRegex(g)
		if err != nil {
			return nil, err
		}
		_ = filepath.WalkDir(base, func(path string, d fs.DirEntry, err error) error {
			if err != nil || d.IsDir() {
				return nil
			}
			rel, err := filepath.Rel(root, path)
			if err != nil {
				return nil
			}
			posix := filepath.ToSlash(rel)
			if re.MatchString(posix) {
				found[posix] = struct{}{}
			}
			return nil
		})
	}
	out := make([]string, 0, len(found))
	for k := range found {
		out = append(out, k)
	}
	sort.Strings(out)
	return out, nil
}
