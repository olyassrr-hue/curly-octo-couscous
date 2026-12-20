/* Relay core C ABI. Generated from the Rust crate; keep in sync with ffi.rs. */
#ifndef RELAY_CORE_H
#define RELAY_CORE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct RelayCore RelayCore;

/* JSON event callback: `event_json` is valid only for the duration of the call. */
typedef void (*RelayEventCallback)(void *ctx, const char *event_json);

/* Create the core for a writable data directory. Returns NULL on error and
 * writes an allocated message to `error_out` (free with relay_string_free). */
RelayCore *relay_core_new(const char *data_dir, char **error_out);

void relay_core_free(RelayCore *core);

/* Free a string returned by this library. */
void relay_string_free(char *value);

/* Protocol version as a static string. */
const char *relay_core_version(void);

/* Register the JSON event listener. Pass NULL to stop it. */
void relay_core_set_event_callback(RelayCore *core,
                                   RelayEventCallback callback,
                                   void *ctx);

/* Run one method. `args_json` may be NULL. Returns an allocated JSON envelope
 * {"ok":true,"data":...} or {"ok":false,"error":"..."}; free with
 * relay_string_free. This call blocks; use a background queue. */
char *relay_core_call(RelayCore *core, const char *method, const char *args_json);

#ifdef __cplusplus
}
#endif

#endif /* RELAY_CORE_H */
