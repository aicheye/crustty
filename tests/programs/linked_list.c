#include <stdio.h>
#include <stdlib.h>
#include <string.h>
struct N {
  int v;
  struct N *n;
};
struct N *push(struct N *h, int v) {
  struct N *x = malloc(sizeof *x);
  x->v = v;
  x->n = h;
  return x;
}
struct N *rev(struct N *h) {
  struct N *p = NULL;
  while (h) {
    struct N *t = h->n;
    h->n = p;
    p = h;
    h = t;
  }
  return p;
}
int main() {
  struct N *h = NULL;
  for (int i = 0; i < 4; i++)
    h = push(h, i);
  h = rev(h);
  for (struct N *p = h; p; p = p->n)
    printf("%d ", p->v);
  printf("\n");
  int k = (h ? h->n : NULL)->v;
  printf("%d\n", k);
  struct N a = {1, NULL}, b = {2, &a};
  printf("%d\n", (k ? &b : &a)->n->v);
  while (h) {
    struct N *t = h;
    h = h->n;
    free(t);
  }
  return k == 1 ? 0 : 1;
}
