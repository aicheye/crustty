#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int len(char *s) {
  int n = 0;
  while (*s++)
    n++;
  return n;
}
int main() {
  char buf[10];
  char *s = "hello";
  int i = 0;
  while (s[i]) {
    buf[i] = s[i];
    i++;
  }
  buf[i] = '\0';
  printf("%s %d\n", buf, len(buf));
  printf("%d\n", len("abc"));
  char *names[3];
  names[0] = "x";
  names[2] = "zed";
  printf("%s %d\n", names[2], (int)sizeof(names));
  printf("%d\n", (int)strlen(buf));
  return 0;
}
