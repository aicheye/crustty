#include <stdio.h>
#include <stdlib.h>
#define SQUARE(x) ((x) * (x))
#define MAX(a, b) ((a) > (b) ? (a) : (b))
#define UNSAFE_DOUBLE(x) x + x
#define NEW(type) ((type *)malloc(sizeof(type)))
#define FOR(i, n) for (int i = 0; i < (n); i++)
#define SWAP(type, a, b) \
    do {                 \
        type tmp = a;    \
        a = b;           \
        b = tmp;         \
    } while (0)
#define PRINT_INT(name, value) printf("%s = %d\n", name, value)
#define ANSWER() 42
#define SIZE 3
#define LAST(array) array[SIZE - 1]

struct Node {
    int value;
};

int add(int a, int b) { return a + b; }

int main(void) {
    PRINT_INT("square", SQUARE(1 + 2));
    PRINT_INT("nested", MAX(SQUARE(3), MAX(4, 5)));
    PRINT_INT("call", SQUARE(add(1, 2)));
    PRINT_INT("precedence", 2 * UNSAFE_DOUBLE(5));
    PRINT_INT("answer", ANSWER());

    int x = 1, y = 2;
    if (x < y)
        SWAP(int, x, y);
    else
        printf("not reached\n");
    printf("%d %d\n", x, y);

    struct Node *node = NEW(struct Node);
    node->value = 7;
    PRINT_INT("node", node->value);
    free(node);

    int numbers[SIZE];
    FOR(i, SIZE) { numbers[i] = SQUARE(i + 1); }
    PRINT_INT("last", LAST(numbers));

#undef SIZE
#define SIZE 2
    PRINT_INT("size", SIZE);
    PRINT_INT("last", LAST(numbers));
    return 0;
}
