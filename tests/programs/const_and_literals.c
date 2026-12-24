#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int slen(const char *s) {
  const char *p = s;
  while (*p)
    p++;
  return p - s;
}
int main() {
  const int a = 3;
  const int t[3] = {1, 2, 3};
  const char *m = "xyz";
  m = m + 1;
  char *const q = NULL;
  printf("%d %d %s %d\n", a, t[1], m, slen(m));
  int u = -7;
  printf("%d %d %d\n", u / 2, u % 3, u >> 1);
  printf("%d\n", 1 << 31 >> 31);
  printf("%d\n", 'a' + 1);
  printf("%d\n", (int)sizeof('a'));
  printf("%d\n", (int)sizeof("abc"));
  int i = 5;
  i = i++ + 1;
  printf("%d\n", i);
  return 0;
}
