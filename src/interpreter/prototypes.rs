//! Declarations of the built-in functions, as in the headers of the C library.

use crate::parser::ast::{BaseType, FunctionType};
use crate::parser::lexer::Token;
use crate::parser::parse::{ParseError, Parser};
use rustc_hash::FxHashMap;
use std::sync::{Arc, OnceLock};

const PROTOTYPES: &str = "
int printf(const char *format, ...);
int fprintf(FILE *stream, const char *format, ...);
int sprintf(char *s, const char *format, ...);
int snprintf(char *s, size_t size, const char *format, ...);
int puts(const char *s);
int fputs(const char *s, FILE *stream);
int putchar(int c);
int putc(int c, FILE *stream);
int fputc(int c, FILE *stream);
int fflush(FILE *stream);

int scanf(const char *format, ...);
int sscanf(const char *s, const char *format, ...);
int getchar(void);
int getc(FILE *stream);
int fgetc(FILE *stream);
char *gets(char *s);
char *fgets(char *s, int size, FILE *stream);

void *malloc(size_t size);
void *calloc(size_t count, size_t size);
void *realloc(void *pointer, size_t size);
void free(void *pointer);
void exit(int code);
int abs(int n);
long labs(long n);
long long llabs(long long n);
int atoi(const char *s);
long atol(const char *s);
double atof(const char *s);
int rand(void);
void srand(unsigned int seed);
void qsort(void *base, size_t count, size_t size,
           int (*compare)(const void *, const void *));
void *bsearch(const void *key, const void *base, size_t count, size_t size,
              int (*compare)(const void *, const void *));

size_t strlen(const char *s);
char *strcpy(char *to, const char *from);
char *strncpy(char *to, const char *from, size_t size);
char *strcat(char *to, const char *from);
char *strncat(char *to, const char *from, size_t size);
int strcmp(const char *a, const char *b);
int strncmp(const char *a, const char *b, size_t size);
char *strchr(const char *s, int c);
char *strrchr(const char *s, int c);
char *strstr(const char *s, const char *part);
char *strdup(const char *s);
void *memset(void *to, int byte, size_t size);
void *memcpy(void *to, const void *from, size_t size);
void *memmove(void *to, const void *from, size_t size);
int memcmp(const void *a, const void *b, size_t size);
void *memchr(const void *s, int byte, size_t size);

int isalpha(int c);
int isdigit(int c);
int isalnum(int c);
int isspace(int c);
int isblank(int c);
int isupper(int c);
int islower(int c);
int ispunct(int c);
int isprint(int c);
int isgraph(int c);
int iscntrl(int c);
int isxdigit(int c);
int toupper(int c);
int tolower(int c);

int isnan(double x);
int isinf(double x);
int isfinite(double x);

time_t time(time_t *result);
clock_t clock(void);
unsigned int sleep(unsigned int seconds);
int usleep(unsigned int microseconds);

void assert(int expression);
int read_int(void);
char read_char(int ignore_whitespace);
void trace_int(int value);
void trace_char(char value);
void trace_bool(bool value);
void trace_double(double value);
void trace_string(const char *value);
void trace_ptr(const void *value);
void trace_msg(const char *message);
void trace_array_int(const int *array, int length);
void trace_2d_array_int(const void *array, int rows, int columns);
void trace_off(void);
void trace_sync(void);
";

/// A function of `<math.h>`. Each has a `float` version, such as `sqrtf`.
#[derive(Clone, Copy)]
pub(crate) enum MathFunction {
    One(fn(f64) -> f64),
    Two(fn(f64, f64) -> f64),
}

const MATH: &[(&str, MathFunction)] = &[
    ("sqrt", MathFunction::One(f64::sqrt)),
    ("cbrt", MathFunction::One(f64::cbrt)),
    ("sin", MathFunction::One(f64::sin)),
    ("cos", MathFunction::One(f64::cos)),
    ("tan", MathFunction::One(f64::tan)),
    ("asin", MathFunction::One(f64::asin)),
    ("acos", MathFunction::One(f64::acos)),
    ("atan", MathFunction::One(f64::atan)),
    ("sinh", MathFunction::One(f64::sinh)),
    ("cosh", MathFunction::One(f64::cosh)),
    ("tanh", MathFunction::One(f64::tanh)),
    ("exp", MathFunction::One(f64::exp)),
    ("exp2", MathFunction::One(f64::exp2)),
    ("log", MathFunction::One(f64::ln)),
    ("log2", MathFunction::One(f64::log2)),
    ("log10", MathFunction::One(f64::log10)),
    ("fabs", MathFunction::One(f64::abs)),
    ("floor", MathFunction::One(f64::floor)),
    ("ceil", MathFunction::One(f64::ceil)),
    ("round", MathFunction::One(f64::round)),
    ("trunc", MathFunction::One(f64::trunc)),
    ("pow", MathFunction::Two(f64::powf)),
    ("atan2", MathFunction::Two(f64::atan2)),
    ("fmod", MathFunction::Two(|x, y| x % y)),
    ("hypot", MathFunction::Two(f64::hypot)),
    ("fmin", MathFunction::Two(f64::min)),
    ("fmax", MathFunction::Two(f64::max)),
];

/// Look up a function of `<math.h>`, by its `double` or `float` name.
pub(crate) fn math_function(name: &str) -> Option<MathFunction> {
    let find = |name| MATH.iter().find(|(known, _)| *known == name);
    let (_, function) = find(name).or_else(|| find(name.strip_suffix('f')?))?;
    Some(*function)
}

/// The type of a built-in function, or `None` if there is none by this name.
pub(crate) fn builtin_type(name: &str) -> Option<&'static Arc<FunctionType>> {
    static TYPES: OnceLock<FxHashMap<String, Arc<FunctionType>>> =
        OnceLock::new();
    // The tests check that the prototypes are valid
    TYPES
        .get_or_init(|| parse_prototypes().unwrap_or_default())
        .get(name)
}

fn parse_prototypes() -> Result<FxHashMap<String, Arc<FunctionType>>, ParseError>
{
    let mut source = PROTOTYPES.to_string();
    for (name, function) in MATH {
        for (ty, suffix) in [("double", ""), ("float", "f")] {
            let params = match function {
                MathFunction::One(_) => format!("{ty} x"),
                MathFunction::Two(_) => format!("{ty} x, {ty} y"),
            };
            source.push_str(&format!("{ty} {name}{suffix}({params});\n"));
        }
    }

    let mut parser = Parser::new(&source)?;
    let mut types = FxHashMap::default();
    while !parser.is_at_end() {
        let base = parser.parse_base_type()?;
        let (ty, name) = parser.parse_declarator(&base)?;
        parser.expect_token(
            &Token::Semicolon(parser.current_location()),
            "Expected ';' after prototype",
        )?;
        if let BaseType::Function(function) = ty.base {
            types.insert(name, function);
        }
    }
    Ok(types)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prototypes_are_valid() {
        let types = parse_prototypes().map_err(|e| e.message).unwrap();
        assert_eq!(types["printf"].params.len(), 1);
        assert!(types["printf"].is_variadic);
        assert_eq!(types["qsort"].params.len(), 4);
        assert_eq!(types["sqrtf"].return_type.to_string(), "float");
    }
}
