#include <stdio.h>

int into_if(int n) {
    if (n > 0) goto positive;
    if (n == 100) {
        printf("not reached\n");
    } else {
        printf("else\n");
        return 0;
    }
    if (0) {
    positive:
        printf("positive %d\n", n);
    } else {
        printf("not reached\n");
    }
    return 1;
}

void into_loops(void) {
    int i = 5;
    goto inside_while;
    while (i < 8) {
        printf("while %d\n", i);
    inside_while:
        i++;
    }

    goto inside_do;
    do {
        printf("not first\n");
    inside_do:
        i--;
    } while (i > 6);

    goto inside_for;
    for (i = 100; i < 9; i++) {
        printf("for %d\n", i);
    inside_for:;
    }

    goto deep;
    for (int row = 0; row < 2; row++) {
        for (int col = 0; col < 2; col++) {
            printf("cell %d %d\n", row, col);
            if (0) {
            deep:
                row = 0;
                col = 0;
                printf("deep\n");
            }
        }
    }
}

void between_branches(int n) {
    if (n) {
        printf("first\n");
        goto other;
    } else {
    other:
        printf("second\n");
    }
}

void into_switch(void) {
    int tries = 0;
    goto two;
    switch (tries) {
        case 1:
            printf("one\n");
            break;
        case 2:
        two:
            printf("two %d\n", tries);
            if (tries++ < 1) goto three;
            break;
        case 3:
        three:
            printf("three\n");
            goto two;
    }
}

void skipped_declaration(void) {
    int round = 0;
again:
    if (round == 1) goto skip;
    int x;
    x = 7;
skip:
    printf("x = %d\n", x);
    if (round++ < 1) goto again;

    goto in_block;
    {
        int y = 1;
    in_block:
        y = 2;
        printf("y = %d\n", y);
    }
}

int main(void) {
    printf("%d\n", into_if(3));
    printf("%d\n", into_if(-3));
    into_loops();
    between_branches(1);
    into_switch();
    skipped_declaration();
    return 0;
}
