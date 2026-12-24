#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main() {
  char c = 127;
  c++;
  printf("%d\n", c);
  char s[] = "a,b,,c";
  int n = 0;
  for (int i = 0; s[i] != '\0'; i++)
    if (s[i] == ',') {
      s[i] = '-';
      n++;
    }
  printf("%s %d\n", s, n);
  printf("tab\there \"q\" \\ \x41\102\n");
  char line[4] = {'a', 'b', 'c'};
  printf("%s|\n", line);
  printf("%c%c", 'o', 'k');
  printf("\n%5.1s|%-4c|%05d|% d\n", "abc", 'x', -42, 7);
  printf("%s\n", 1 ? "yes" : "no");
  int cnt[26] = {0};
  char *w = "hello";
  for (char *p = w; *p; p++)
    cnt[*p - 'a']++;
  printf("%d\n", cnt['l' - 'a']);
  return 0;
}
