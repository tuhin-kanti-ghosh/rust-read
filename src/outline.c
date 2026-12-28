#include <poppler.h>

// Let the platform's headers handle Poppler's action union and bit fields.
// Only internal navigation actions are useful in the chapter list.
typedef void (*emit_fn)(void *, const char *, int, int);
static void visit(PopplerDocument *doc, PopplerIndexIter *it, int depth,
                  int *remaining, emit_fn emit, void *data) {
    if (!it) return;
    do {
        if (*remaining <= 0) break;
        --*remaining;
        PopplerAction *a = poppler_index_iter_get_action(it);
        if (a && a->type == POPPLER_ACTION_GOTO_DEST && a->any.title) {
            PopplerDest *d = a->goto_dest.dest, *resolved = NULL;
            if (d && d->type == POPPLER_DEST_NAMED && d->named_dest) {
                resolved = poppler_document_find_dest(doc, d->named_dest);
                d = resolved;
            }
            if (d && d->type != POPPLER_DEST_UNKNOWN && d->page_num > 0)
                emit(data, a->any.title, d->page_num - 1, depth);
            if (resolved) poppler_dest_free(resolved);
        }
        if (a) poppler_action_free(a);
        if (depth < 32 && *remaining > 0)
            visit(doc, poppler_index_iter_get_child(it), depth + 1, remaining, emit, data);
    } while (poppler_index_iter_next(it));
    poppler_index_iter_free(it);
}
void rr_outline(PopplerDocument *doc, emit_fn emit, void *data) {
    int remaining = 10000;
    visit(doc, poppler_index_iter_new(doc), 0, &remaining, emit, data);
}
