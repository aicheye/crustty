#include <stdio.h>

enum Color { RED, GREEN = 5, BLUE };
typedef enum { LOW = -1, MID, HIGH } Level;
enum { SIZE = 2 + 1, MASK = 1 << 4 | 1 };

enum Color next(enum Color c) {
    switch (c) {
        case RED:
            return GREEN;
        case GREEN:
            return BLUE;
        default:
            return RED;
    }
}

int main(void) {
    enum Color c = RED;
    for (int i = 0; i < SIZE; i++) {
        printf("%d ", c);
        c = next(c);
    }
    printf("\n");

    Level level = HIGH;
    int table[SIZE] = {LOW, MID, level};
    printf("%d %d %d %d\n", table[0], table[1], table[2], MASK);
    printf("%d\n", (int)sizeof(enum Color));

    enum Local { A = 'a', B } letter = B;
    printf("%c\n", letter);
    {
        int RED = 99; /* a variable can hide a constant */
        printf("%d\n", RED);
    }
    printf("%d\n", RED);
    return 0;
}
