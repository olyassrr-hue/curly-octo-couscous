/* C ABI for relay-core. Keep in step with core/src/ffi.rs. */
#ifndef RELAY_CORE_H
#define RELAY_CORE_H

#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct RelayCore RelayCore;

/* ctx is the pointer given to relay_core_set_event_callback.
   event_json is a UTF-8 CoreEvent JSON string that lives only for the call. */
typedef void (*RelayEventCallback)(void *ctx, const char *event_json);

/* Create the core for a writable data directory.
   Returns NULL on error; error_out (when not NULL) holds a message to free
   with relay_string_free. */
RelayCore *relay_core_new(const char *data_dir, char **error_out);
void relay_core_free(RelayCore *core);

/* Register the JSON event callback. Pass NULL to stop the listener. */
void relay_core_set_event_callback(RelayCore *core, RelayEventCallback cb, void *ctx);

/* Run one method with a JSON object of arguments.
   Returns {"ok":true,"data":...} or {"ok":false,"error":"..."}.
   The call blocks, so run it off the main thread. Free with relay_string_free. */
char *relay_core_call(RelayCore *core, const char *method, const char *args_json);
void relay_string_free(char *value);

const char *relay_core_version(void);

#ifdef __cplusplus
}
#endif

#endif /* RELAY_CORE_H */
