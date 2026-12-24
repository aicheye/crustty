#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define N 4
#define M (N * 2)
#define MSG                                                                    \
  "hi"                                                                         \
  " there"
#ifndef X
#endif
int a[N + 1];
int main() {
  for (int i = 0; i < N; i++)
    a[i] = M - i;
  printf("%d %d %s %d\n", a[3], a[4], MSG, (int)(sizeof(a) / sizeof(a[0])));
  return 0;
}
