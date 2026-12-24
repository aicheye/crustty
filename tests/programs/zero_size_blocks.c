#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(void) {
    char *a = malloc(0);
    char *b = malloc(0);
    int *c = calloc(0, sizeof(int));
    printf("%d %d\n", a != NULL, a != b);
    memset(a, 0, 0);
    memcpy(a, b, 0);
    for (int i = 0; i < 0; i++) {
        c[i] = i;
    }
    free(a);
    free(b);
    free(c);
    free(NULL);
    return 0;
}
