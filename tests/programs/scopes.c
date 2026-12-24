#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int x = 1;
int f(int n) {
static_:;
  int x = n;
  if (n > 0) {
    int x = f(n - 1);
    return x + n;
  }
  return x;
}
int main() {
  printf("%d %d\n", f(4), x);
  for (int x = 0; x < 2; x++) {
    int x = 5;
    x++;
    printf("%d ", x);
  }
  printf("%d\n", x);
  {
    int x = 7;
    {
      int *p = &x;
      int x = 8;
      *p += 1;
      printf("%d ", x);
    }
    printf("%d\n", x);
  }
  int y = 0;
  int k = 3;
  do {
    int z = k;
    y += z;
  } while (--k);
  printf("%d\n", y);
  if (y)
    ;
  else
    printf("no\n");
  return 0;
}
