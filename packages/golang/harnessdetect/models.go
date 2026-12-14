package harnessdetect

import (
	"errors"
	"slices"
)

// HarnessModels describes the models hosted by the company behind a harness.
type HarnessModels struct {
	Status string `json:"status"`
	// ModelsDev lists the models.dev provider ids FirstParty is generated from.
	ModelsDev []string `json:"modelsDev,omitempty"`
	// FirstParty is present only when Status is supported.
	FirstParty []string `json:"firstParty,omitempty"`
	Sources    []string `json:"sources"`
	Confidence string   `json:"confidence"`
	Notes      string   `json:"notes,omitempty"`
}

// HarnessModelsRecord exposes first-party model metadata for one harness.
type HarnessModelsRecord struct {
	Key    string        `json:"key"`
	Name   string        `json:"name"`
	Models HarnessModels `json:"models"`
}

// GetHarnessModels returns first-party model metadata for one harness by key
// or alias.
func GetHarnessModels(input string) (HarnessModelsRecord, error) {
	h, ok := getHarnessDefinition(input)
	if !ok {
		return HarnessModelsRecord{}, errors.New("Unknown harness: " + input)
	}
	return HarnessModelsRecord{Key: h.Key, Name: h.Name, Models: cloneModels(h.Models)}, nil
}

// ListHarnessModels returns first-party model metadata for all harnesses.
func ListHarnessModels() []HarnessModelsRecord {
	loadMatrix()
	out := make([]HarnessModelsRecord, len(matrix.Harnesses))
	for i, h := range matrix.Harnesses {
		out[i] = HarnessModelsRecord{Key: h.Key, Name: h.Name, Models: cloneModels(h.Models)}
	}
	return out
}

func cloneModels(models HarnessModels) HarnessModels {
	out := models
	out.ModelsDev = slices.Clone(models.ModelsDev)
	out.FirstParty = slices.Clone(models.FirstParty)
	out.Sources = slices.Clone(models.Sources)
	return out
}
