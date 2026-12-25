#include <assert.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>

/* A CS 136 style abstract data type: opaque struct, doubling, const params */
struct sequence;
typedef struct sequence *Sequence;

Sequence sequence_create(void);
void sequence_destroy(Sequence s);
int sequence_length(const struct sequence *s);
void sequence_insert_at(Sequence s, int pos, int val);
int sequence_remove_at(Sequence s, int pos);
bool sequence_equiv(const struct sequence *a, const struct sequence *b);

struct sequence {
  int length;
  int maxlen;
  int *data;
};

struct llnode {
  void *item;
  struct llnode *next;
};
struct queue {
  struct llnode *front, *back;
};

Sequence sequence_create(void) {
  Sequence s = malloc(sizeof(struct sequence));
  s->length = 0;
  s->maxlen = 1;
  s->data = malloc(s->maxlen * sizeof(int));
  return s;
}
void sequence_destroy(Sequence s) {
  assert(s);
  free(s->data);
  free(s);
}
int sequence_length(const struct sequence *s) { return s->length; }
void sequence_insert_at(Sequence s, int pos, int val) {
  assert(s != NULL && 0 <= pos && pos <= s->length);
  if (s->length == s->maxlen) {
    s->maxlen *= 2;
    s->data = realloc(s->data, s->maxlen * sizeof(int));
  }
  for (int i = s->length; i > pos; --i) s->data[i] = s->data[i - 1];
  s->data[pos] = val;
  ++s->length;
}
int sequence_remove_at(Sequence s, int pos) {
  assert(s && pos < s->length);
  const int removed = s->data[pos];
  for (int i = pos; i < s->length - 1; ++i) s->data[i] = s->data[i + 1];
  --s->length;
  return removed;
}
bool sequence_equiv(const struct sequence *a, const struct sequence *b) {
  if (a->length != b->length) return false;
  for (int i = 0; i < a->length; ++i) {
    if (a->data[i] != b->data[i]) return false;
  }
  return true;
}

void enqueue(struct queue *q, void *item) {
  struct llnode *node = malloc(sizeof(struct llnode));
  *node = (struct llnode){item, NULL};
  if (q->back) q->back->next = node;
  else q->front = node;
  q->back = node;
}
void *dequeue(struct queue *q) {
  struct llnode *old = q->front;
  void *item = old->item;
  q->front = old->next;
  if (!q->front) q->back = NULL;
  free(old);
  return item;
}

int main(void) {
  Sequence s = sequence_create();
  Sequence t = sequence_create();
  for (int i = 0; i < 9; ++i) {
    sequence_insert_at(s, 0, i * i);
    sequence_insert_at(t, sequence_length(t), (8 - i) * (8 - i));
  }
  printf("%d %d %s\n", sequence_length(s), sequence_equiv(s, t),
         sequence_equiv(s, t) ? "same" : "different");
  int removed = sequence_remove_at(s, 0);
  printf("%d %d %d\n", removed, s->data[0], sequence_equiv(s, t));
  sequence_destroy(s);
  sequence_destroy(t);

  struct queue q = {NULL, NULL};
  int numbers[] = {1, 2, 3};
  double pi = 3.14;
  for (int i = 0; i < 3; ++i) enqueue(&q, &numbers[i]);
  enqueue(&q, &pi);
  while (q.front != q.back) printf("%d ", *(int *)dequeue(&q));
  double *last = dequeue(&q);
  printf("%.2f\n", *last);
  return 0;
}
