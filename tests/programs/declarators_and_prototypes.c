#include <stdio.h>
#include <stdlib.h>
int add(int, int);
int sub(int a, int b);
struct S {
  int a, b;
  int arr[3];
};
int main() {
  int a = 1, b = 2, *p = &a;
  struct S s;
  s.b = 4;
  s.arr[1] = 6;
  printf("%d %d %d %d\n", a + b, *p, s.b, s.arr[1]);
  for (int i = 0, j = 5; i < j; i++, j--)
    printf("%d%d ", i, j);
  printf("\n");
  printf("%d %d\n", add(1, 2), sub(5, 3));
  return 0;
}
int add(int a, int b) { return a + b; }
int sub(int a, int b) { return a - b; }
