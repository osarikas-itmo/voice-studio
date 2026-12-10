/* The system HTTP parser owns framing, timeouts and socket I/O. */
#define _POSIX_C_SOURCE 200809L
#include <microhttpd.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#define MAX_BODY (64U * 1024U * 1024U)
#define MAX_MODEL_UPLOAD (384U * 1024U * 1024U)

struct body {
    unsigned char *data;
    size_t size;
    size_t capacity;
    FILE *upload;
};

extern int studio_route(void *, const char *, const char *, const unsigned char *, size_t, int);

static enum MHD_Result send_response(struct MHD_Connection *c, struct MHD_Response *r,
        unsigned int status, const char *type, const char *extra_name, const char *extra_value) {
    if (!r) return MHD_NO;
    MHD_add_response_header(r, "Content-Type", type);
    MHD_add_response_header(r, "X-Content-Type-Options", "nosniff");
    MHD_add_response_header(r, "Cache-Control", "no-store");
    MHD_add_response_header(r, "Referrer-Policy", "no-referrer");
    MHD_add_response_header(r, "Content-Security-Policy",
        "default-src 'self'; style-src 'self' 'unsafe-inline'; media-src 'self' blob:; frame-ancestors 'none'");
    if (extra_name) MHD_add_response_header(r, extra_name, extra_value);
    enum MHD_Result result = MHD_queue_response(c, status, r);
    MHD_destroy_response(r);
    return result;
}

int studio_text(void *connection, unsigned int status, const char *type, const void *data, size_t size,
        const char *extra_name, const char *extra_value) {
    return send_response(connection, MHD_create_response_from_buffer(size, (void *)data, MHD_RESPMEM_MUST_COPY),
                         status, type, extra_name, extra_value);
}

int studio_file(void *connection, unsigned int status, const char *type, int fd, uint64_t size,
        uint64_t offset, const char *content_range, const char *disposition) {
    struct MHD_Response *r = MHD_create_response_from_fd_at_offset64(size, fd, offset);
    if (!r) { close(fd); return MHD_NO; }
    MHD_add_response_header(r, "Accept-Ranges", "bytes");
    if (content_range) MHD_add_response_header(r, "Content-Range", content_range);
    return send_response(connection, r, status, type, disposition ? "Content-Disposition" : NULL, disposition);
}

const char *studio_header(void *connection, const char *name) {
    return MHD_lookup_connection_value(connection, MHD_HEADER_KIND, name);
}

const char *studio_query(void *connection, const char *name) {
    return MHD_lookup_connection_value(connection, MHD_GET_ARGUMENT_KIND, name);
}

static enum MHD_Result receive(void *context, struct MHD_Connection *c, const char *url,
        const char *method, const char *version, const char *data, size_t *size, void **state) {
    (void)context;
    (void)version;
    if (!*state) {
        struct body *body = calloc(1, sizeof(struct body));
        if (!body) return MHD_NO;
        *state = body;
        if (!strcmp(method, "POST") && (!strcmp(url, "/api/rvc/models/import") ||
            !strcmp(url, "/api/rvc/inputs") || !strncmp(url, "/api/rvc/models/", 16))) {
            body->upload = tmpfile();
            if (!body->upload) return MHD_NO;
        }
        return MHD_YES;
    }
    struct body *body = *state;
    if (*size) {
        size_t limit = body->upload ? MAX_MODEL_UPLOAD : MAX_BODY;
        if (*size > limit - body->size) {
            const char message[] = "{\"detail\":\"Файл превышает лимит загрузки.\"}";
            return studio_text(c, 413, "application/json", message, sizeof(message) - 1, NULL, NULL);
        }
        if (body->upload) {
            if (fwrite(data, 1, *size, body->upload) != *size) return MHD_NO;
            body->size += *size;
            *size = 0;
            return MHD_YES;
        }
        size_t needed = body->size + *size;
        if (needed > body->capacity) {
            size_t capacity = body->capacity ? body->capacity * 2 : 8192;
            if (capacity < needed) capacity = needed;
            unsigned char *buffer = realloc(body->data, capacity);
            if (!buffer) return MHD_NO;
            body->data = buffer;
            body->capacity = capacity;
        }
        memcpy(body->data + body->size, data, *size);
        body->size = needed;
        *size = 0;
        return MHD_YES;
    }
    if (body->upload) {
        if (fflush(body->upload) || fseek(body->upload, 0, SEEK_SET)) return MHD_NO;
        return studio_route(c, method, url, NULL, body->size, fileno(body->upload));
    }
    return studio_route(c, method, url, body->data, body->size, -1);
}

static void completed(void *context, struct MHD_Connection *c, void **state,
        enum MHD_RequestTerminationCode code) {
    (void)context;
    (void)c;
    (void)code;
    struct body *body = *state;
    if (body) { if (body->upload) fclose(body->upload); free(body->data); free(body); }
}

extern void *studio_events_open(void);
extern ssize_t studio_events_read(void *, uint64_t, char *, size_t);
extern void studio_events_close(void *);

int studio_events(void *connection) {
    void *state = studio_events_open();
    struct MHD_Response *response = MHD_create_response_from_callback(
        MHD_SIZE_UNKNOWN, 4096, studio_events_read, state, studio_events_close);
    if (!response) {
        studio_events_close(state);
        return MHD_NO;
    }
    return send_response(connection, response, 200, "text/event-stream; charset=utf-8",
                         "X-Accel-Buffering", "no");
}

void *studio_http_start(int fd) {
    unsigned int flags = MHD_USE_INTERNAL_POLLING_THREAD | MHD_USE_THREAD_PER_CONNECTION | MHD_USE_POLL;
    return MHD_start_daemon(flags, 0, NULL, NULL, receive, NULL,
        MHD_OPTION_LISTEN_SOCKET, fd,
        MHD_OPTION_NOTIFY_COMPLETED, completed, NULL,
        MHD_OPTION_CONNECTION_LIMIT, 48U,
        MHD_OPTION_CONNECTION_TIMEOUT, 30U,
        MHD_OPTION_END);
}

void studio_http_stop(void *server) {
    MHD_stop_daemon(server);
}

#include <json-c/json.h>
struct json_object *studio_json_keys(struct json_object *object) {
    struct json_object *keys = json_object_new_array();
    json_object_object_foreach(object, key, value) {
        (void)value;
        json_object_array_add(keys, json_object_new_string(key));
    }
    return keys;
}
