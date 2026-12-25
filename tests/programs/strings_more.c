#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(void) {
  char buffer[20] = "Hello";
  strncat(buffer, ", World", 4);
  puts(buffer);
  strncpy(buffer, "abcdefgh", 3);
  puts(buffer);
  printf("%d %d %d\n", strncmp("apple", "apply", 4), strcmp("a", "b") < 0,
         strncmp("b", "a", 1) > 0);
  char *s = "find the needle";
  printf("%ld %ld %s\n", strchr(s, 'e') - s, strrchr(s, 'e') - s,
         strstr(s, "need"));
  printf("%d %d\n", strchr(s, 'z') == NULL, strstr(s, "zz") == NULL);
  char *copy = strdup(s);
  for (char *c = copy; *c; c++) *c = toupper(*c);
  puts(copy);
  memmove(copy + 2, copy, 5);
  puts(copy);
  printf("%d %d\n", memcmp("abc", "abc", 3), memcmp("abc", "abd", 3) < 0);
  free(copy);
  printf("%d %d %d %d\n", isalpha('x') != 0, isdigit('5') != 0,
         isspace('\n') != 0, ispunct('a') != 0);
  printf("%d %ld %.2f %d\n", atoi("  42abc"), atol("-9000000000"), atof("2.75"),
         atoi("x"));
  int a, count;
  char word[10], c;
  double d;
  count = sscanf("12 abc 3.5 x", "%d %9s %lf %c", &a, word, &d, &c);
  printf("%d %d %s %.1f %c\n", count, a, word, d, c);
  printf("%d ", sscanf("7,8", "%d,%d", &a, &count));
  printf("%d %d\n", a, count);
  printf("%d\n", sscanf("", "%d", &a));
  printf("%s\n", sscanf("abc123", "%[a-z]%d", word, &a) == 2 ? word : "no");
  char bytes[3];
  memset(bytes, 'z', sizeof bytes);
  printf("%.3s\n", bytes);
  printf("%d %d %d\n", abs(-4), 'a' - 'A', tolower('Q'));
  srand(42);
  printf("%d ", rand());
  printf("%d\n", rand() % 6 + 1);
  if (strlen(s) - 20 > 0) printf("size_t is unsigned\n");
  return 0;
}
