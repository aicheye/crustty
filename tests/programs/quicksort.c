#include <stdio.h>
#include <stdlib.h>
#include <string.h>
void swap(int *a, int *b) {
  int t = *a;
  *a = *b;
  *b = t;
}
int part(int a[], int lo, int hi) {
  int p = a[hi], i = lo - 1;
  for (int j = lo; j < hi; j++)
    if (a[j] < p)
      swap(&a[++i], &a[j]);
  swap(&a[i + 1], &a[hi]);
  return i + 1;
}
void qs(int a[], int lo, int hi) {
  if (lo < hi) {
    int p = part(a, lo, hi);
    qs(a, lo, p - 1);
    qs(a, p + 1, hi);
  }
}
void rev(char *s) {
  char *e = s;
  while (*e)
    e++;
  e--;
  while (s < e) {
    char t = *s;
    *s++ = *e;
    *e-- = t;
  }
}
int main() {
  int a[] = {9, 3, 7, 1, 8, 2, 5};
  int n = sizeof(a) / sizeof(*a);
  qs(a, 0, n - 1);
  for (int i = 0; i < n; i++)
    printf("%d ", a[i]);
  printf("\n");
  char s[] = "hello";
  rev(s);
  printf("%s\n", s);
  return 0;
}
