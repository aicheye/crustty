#include <stdio.h>
#include <stdlib.h>
int f(char c) { return c; }
char g(int x) { return x; }
int main() {
  char c;
  c = 300;
  printf("%d\n", c);
  printf("%d %d\n", f(300), g(300));
  printf("%d\n", (char)300);
  printf("%d %d\n", -'a', ~'a');
  int x;
  x = 'a';
  x = x * 1000;
  printf("%d\n", x);
  c = 'a';
  c += 1;
  printf("%c\n", c);
  c++;
  printf("%c\n", c);
  return 0;
}
