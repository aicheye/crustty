#include <stdio.h>

extern int later;
static int counter = 10;
static int next(void);
const double RATE = 1.13;
int tentative;
int tentative;

int next_id(void) {
  static int id = 100;
  static int calls;
  calls++;
  id += calls;
  return id;
}
int other(void) {
  static int id = 1;
  { static int id = 5; id++; if (id > 6) return id; }
  return id++;
}
inline static long int unsigned twice(register int x) { return 2 * x; }

int main(void) {
  extern int later;
  int helper(int);
  printf("%d %d %d\n", next_id(), 0, 0);
  printf("%d\n", next_id());
  printf("%d\n", next_id());
  printf("%d ", other());
  printf("%d ", other());
  printf("%d\n", other());
  printf("%d %d %d %.2f\n", later, next(), tentative, RATE);
  printf("%lu %d\n", twice(4), helper(3));
  volatile int v = 1;
  int *restrict p = (int *)&v;
  int *const fixed = p;
  *fixed = 5;
  printf("%d\n", *p);
  return 0;
}
int later = 77;
static int next(void) { return ++counter; }
int helper(int x) { return x * later; }
