#include <stdio.h>
#include <stdlib.h>
struct T {
  int v;
  struct T *l;
  struct T *r;
};
struct T *ins(struct T *t, int v) {
  if (t == NULL) {
    t = malloc(sizeof(struct T));
    t->v = v;
    t->l = NULL;
    t->r = NULL;
    return t;
  }
  if (v < t->v)
    t->l = ins(t->l, v);
  else
    t->r = ins(t->r, v);
  return t;
}
void pr(struct T *t) {
  if (!t)
    return;
  pr(t->l);
  printf("%d ", t->v);
  pr(t->r);
}
void fr(struct T *t) {
  if (!t)
    return;
  fr(t->l);
  fr(t->r);
  free(t);
}
int main() {
  struct T *r = NULL;
  int a[5];
  a[0] = 5;
  a[1] = 2;
  a[2] = 8;
  a[3] = 1;
  a[4] = 9;
  for (int i = 0; i < 5; i++)
    r = ins(r, a[i]);
  pr(r);
  printf("\n");
  fr(r);
  return 0;
}
