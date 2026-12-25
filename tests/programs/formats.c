#include <stdio.h>

int main(void) {
  double values[] = {0, 1, 0.1, 1.0 / 3, 100000, 1234567, 1e-5, 123.456, 1e100,
                     -2.5};
  for (int i = 0; i < 10; i++) {
    double x = values[i];
    printf("[%f] [%e] [%g] [%.2f] [%10.3f] [%-10.1f] [%+g]\n", x, x, x, x, x,
           x, x);
    printf("[%.0e] [%.3g] [%010.2f] [%G] [%E] [% .1f]\n", x, x, x, x, x, x);
  }
  printf("[%#g] [%f] [%F] [%g]\n", 1.0, 1e300 * 1e10, -1e300 * 1e10, 1e15);
  printf("[%5d] [%-5d] [%05d] [%+d] [% i] [%.3d]\n", 42, 42, 42, 42, 42, 42);
  printf("[%hd] [%hhd] [%hu] [%hhu]\n", 70000, 300, 70000, 300);
  printf("[%8ld] [%-20lld] [%lu]\n", 123456789012L, -5LL, 7UL);
  printf("[%s] [%10s] [%-10s] [%.2s]\n", "text", "text", "text", "text");
  printf("[%c] [%5c] [%-5c] [%%]\n", 'x', 'y', 'z');
  printf("[%*d] [%-*d] [%.*f]\n", 6, 42, 6, 42, 3, 3.14159);
  int count = printf("caf\xc3\xa9\n");
  printf("%d\n", count);
  putchar(0xc3);
  putchar(0xa9);
  putchar('\n');
  char text[32];
  printf("%d ", sprintf(text, "%d-%s", 12, "ab"));
  puts(text);
  printf("%d ", snprintf(text, 5, "%s", "long string"));
  puts(text);
  fprintf(stdout, "%s\n", "to stdout");
  fputs("fputs\n", stdout);
  fputc('!', stdout);
  putc('\n', stdout);
  fflush(stdout);
  return 0;
}
