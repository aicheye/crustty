#include <stdio.h>

struct point { int x, y; };
struct line { struct point from, to; const char *name; };
struct time { int hours, minutes; };

int norm1(struct point p) { return p.x + p.y; }
int total(const int *a, int n) { return n ? a[0] + total(a + 1, n - 1) : 0; }

int main(void) {
  struct time t = {.minutes = 30, .hours = 18};
  struct line l = {.to = {3, 4}, .from.y = 2, .name = "L"};
  int a[10] = {1, [4] = 5, 6, [9] = 10};
  int b[] = {[5] = 1};
  int m[2][2] = {[1] = {7, 8}};
  struct point ps[3] = {[1].x = 4, [2] = {.y = 9}};
  char s[] = {"braces"};
  printf("%d:%d\n", t.hours, t.minutes);
  printf("%d %d %d %d %s\n", l.from.x, l.from.y, l.to.x, l.to.y, l.name);
  for (int i = 0; i < 10; i++) printf("%d ", a[i]);
  printf("%zu %d %d %d %d\n", sizeof b / sizeof b[0], m[1][0], ps[1].x, ps[2].y,
         m[0][0]);
  printf("%d\n", norm1((struct point){5, 6}));
  struct point p;
  p = (struct point){.y = 1};
  struct point *q = &(struct point){7, 8};
  q->x++;
  printf("%d %d %d %d\n", p.x, p.y, q->x, q->y);
  printf("%d %s %zu\n", total((int[]){1, 2, 3}, 3), s, sizeof s);
  return 0;
}
