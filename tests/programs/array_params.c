#include <stdio.h>
#include <stdlib.h>
int sum(int a[], int n) {
  int s = 0;
  for (int i = 0; i < n; i++)
    s += a[i];
  return s;
}
void set(int *a, int i, int v) { a[i] = v; }
int main() {
  int a[3];
  a[0] = 1;
  a[1] = 2;
  a[2] = 3;
  set(a, 1, 20);
  printf("%d\n", sum(a, 3));
  printf("%d\n", sum(a + 1, 2));
  return 0;
}
