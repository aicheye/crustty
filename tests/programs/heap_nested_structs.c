#include <stdio.h>
#include <stdlib.h>
struct P {
  int x;
  int y;
};
struct R {
  struct P a;
  struct P b;
  struct R *next;
};
int main() {
  struct R *r = malloc(sizeof(struct R));
  r->a.x = 1;
  r->b.y = 4;
  r->next = NULL;
  printf("%d %d\n", r->a.x, r->b.y);
  if (r->next)
    printf("bad\n");
  struct P t;
  t.x = 5;
  t.y = 6;
  r->a = t;
  printf("%d\n", r->a.y);
  struct R *arr = malloc(3 * sizeof(struct R));
  arr[1].b.x = 3;
  arr[2].a.y = 11;
  (*(arr + 1)).a.x = 4;
  printf("%d %d %d\n", arr[1].b.x, arr[2].a.y, arr[1].a.x);
  free(arr);
  free(r);
  return 0;
}
