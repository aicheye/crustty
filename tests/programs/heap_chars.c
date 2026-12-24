#include <stdio.h>
#include <stdlib.h>
int main() {
  char *s = malloc(4);
  s[0] = 'a';
  s[1] = s[0] + 1;
  s[2] = 'c';
  s[3] = 0;
  printf("%s\n", s);
  *(s + 1) = 'X';
  printf("%s\n", s);
  free(s);
  return 0;
}
