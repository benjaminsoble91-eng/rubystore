// The engine (Rust, core/). Strings handed to the callbacks are only good until they return.
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
typedef void (*ruby_ask_fn)(uint64_t token, const char *what, const char *json, const uint8_t *body, size_t n);
typedef void (*ruby_push_fn)(const char *kind, const char *json);
void ruby_start(const char *config, ruby_ask_fn ask, ruby_push_fn push);
void ruby_call(uint64_t id, const char *method, const char *params);
void ruby_answer(uint64_t token, bool ok, const uint8_t *data, size_t n);
void ruby_progress(uint64_t token, uint64_t done, uint64_t total);
void ruby_stale(void);
void ruby_log(const char *message);
