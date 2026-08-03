

# CRusTTY

Un intérprete de C pedagógico con capacidades de depuración de viaje en el tiempo, construido en Rust con una interfaz de usuario basada en terminal.

![CRusTTY Screenshot](crustty.png)

## Descripción general

CRusTTY es una herramienta educativa para comprender la ejecución de programas en C. Proporciona:

- **Ejecución interactiva**: Avanza por el código C línea por línea
- **Depuración de viaje en el tiempo**: Avanza hacia atrás y hacia adelante a través del historial de ejecución
- **Visualización de memoria**: Vista en tiempo real de la memoria de pila y montículo
- **Salida de terminal**: Ve la salida de `printf` mientras tu programa se ejecuta

## Características

### Subconjunto de C soportado

- **Tipos de datos**: `int`, `char`, `void`, structs, punteros, arrays
- **Flujo de control**: `if/else`, `while`, `for`, `do-while`, `switch/case`
- **Operadores**: Aritméticos, lógicos, a nivel de bits, de comparación, ternario
- **Memoria**: Variables locales basadas en pila, asignación dinámica de montículo mediante `malloc`/`free`
- **Funciones integradas**: `printf` y `scanf` (con especificadores de formato), `malloc`, `free`, `sizeof`

### Interfaz TUI

La interfaz de terminal proporciona múltiples paneles:

- **Código fuente**: Código C con resaltado de sintaxis e indicador de línea de ejecución
- **Pila**: Pila de llamadas con variables locales y sus valores
- **Montículo**: Asignaciones de memoria dinámica con información de tipo
- **Terminal**: Salida de `printf` y solicitudes de entrada de `scanf`
- **Barra de estado**: Atajos de teclado y estado de ejecución

### Atajos de teclado

- `n` / `Espacio`: Avanzar un paso
- `b`: Retroceder un paso
- `c`: Continuar ejecución
- `r`: Reiniciar programa
- `q`: Salir
- `Esc`: Salir del modo de entrada (en la solicitud de entrada de `scanf`)
- Teclas de flecha: Navegar por los paneles de pila/montículo

## Inicio rápido

Los binarios precompilados para las siguientes plataformas estarán disponibles en la sección de lanzamientos del repositorio de GitHub:

- Windows (x86_64 y ARM)
- macOS (x86_64 y ARM)
- Linux (x86_64 y ARM)

Descarga el binario (`.zip`) adecuado para tu plataforma, extráelo y agrega el directorio que contiene el binario a tu PATH.

## Uso

```bash
crustty <source.c | example_name>
```

Ejemplos:

```bash
# Ejecutar el ejemplo completo incluido (demostración de características)
crustty default

# Ejecutar tu propio archivo C
crustty path/to/your/file.c
```

## Instalación desde el código fuente

### Requisitos previos

- Cadena de herramientas de Rust (1.70 o posterior)
- Terminal con soporte para Unicode y colores

### Compilación

```bash
cargo build --release
```

El binario estará disponible en `target/release/crustty`.

## Estructura del proyecto

La base de código está organizada en módulos enfocados para su mantenibilidad:

```markdown
src/
├── main.rs                     # Punto de entrada y manejo de argumentos de CLI
├── lib.rs                      # Raíz de la biblioteca y API pública
│
├── parser/                     # Analizador sintáctico de C (fuente → AST)
│   ├── mod.rs                  # Resumen del módulo
│   ├── lexer.rs                # Analizador léxico: texto fuente → flujo de Tokens
│   ├── parse.rs                # Punto de entrada del analizador sintáctico (estructura Parser)
│   ├── declarations.rs         # Análisis de declaraciones de structs/funciones
│   ├── statements.rs           # Análisis de sentencias
│   ├── expressions.rs          # Análisis de expresiones con escalada de precedencia
│   └── ast.rs                  # Definiciones de tipos de nodos AST
│
├── interpreter/                # Intérprete de C (AST → ejecución)
│   ├── mod.rs                  # Resumen del módulo y documentación del modelo de ejecución
│   ├── engine.rs               # Estructura del intérprete, run(), rewind(), instantáneas
│   ├── statements.rs           # Despacho de sentencias (if, while, decl, …)
│   ├── expressions.rs          # Evaluación de expresiones (archivo más grande)
│   ├── builtins.rs             # Funciones integradas (printf, scanf, malloc, free)
│   ├── type_system.rs          # Ayudantes de inferencia de tipos
│   ├── loops.rs                # Ejecución de bucles while / do-while / for
│   ├── jumps.rs                # Ejecución de return / switch
│   ├── heap_serial.rs          # Serialización de valor ↔ bytes de montículo
│   ├── errors.rs               # Enum RuntimeError
│   ├── constants.rs            # Constantes de espacio de direcciones
│   └── ops/                    # Implementaciones de operadores (impl Interpreter)
│       ├── mod.rs              # Declaraciones de submódulos
│       ├── binary.rs           # Aritméticos, comparación, a nivel de bits, asignación compuesta
│       ├── unary.rs            # Negación, NOT, incremento/decremento
│       ├── assign.rs           # Asignación a lvalues
│       ├── access.rs           # Lectura de lvalues y resolución de direcciones
│       └── structs.rs          # Inicialización de structs y ayudantes de desplazamiento de campos
│
├── memory/                     # Modelo de memoria en tiempo de ejecución
│   ├── mod.rs                  # sizeof, ayudantes de aritmética de punteros
│   ├── stack.rs                # Marcos de llamada y variables locales
│   ├── heap.rs                 # Asignador de montículo first-fit
│   └── value.rs                # Enum Value (Int, Char, Pointer, Struct, …)
│
├── snapshot/                   # Depuración de viaje en el tiempo
│   └── mod.rs                  # Snapshot, SnapshotManager, MockTerminal
│
└── ui/                         # Interfaz de usuario de terminal (ratatui + crossterm)
    ├── mod.rs                  # Reexportaciones del módulo
    ├── app.rs                  # Estructura App, bucle de eventos, enfoque de paneles, entrada scanf
    ├── theme.rs                # Paleta de colores (DEFAULT_THEME)
    └── panes/                  # Funciones de renderizado de paneles sin estado
        ├── mod.rs              # Reexportaciones para todos los módulos de paneles
        ├── source.rs           # Panel de código fuente con resaltado de sintaxis
        ├── stack.rs            # Panel de visualización de la pila de llamadas
        ├── heap.rs             # Panel de visualización de bloques de montículo
        ├── terminal.rs         # Panel de salida de terminal printf / scanf
        ├── status.rs           # Barra de estado (atajos de teclado, contador de pasos)
        └── utils/              # Ayudantes de renderizado compartidos
            ├── mod.rs          # Reexportaciones desde submódulos
            ├── formatting.rs   # Formateo de valor/dirección
            ├── memory.rs       # Ayudantes de extracción de datos de pila/montículo
            └── rendering.rs    # Constructores de span/línea de ratatui de bajo nivel
```

## Arquitectura

### Analizador sintáctico (Parser)

Analizador sintáctico de descenso recursivo escrito a mano con:

- Escalada de precedencia para operadores binarios
- Informes de errores exhaustivos con ubicaciones en el código fuente
- Representación completa AST de la estructura del programa

### Intérprete

Ejecuta el AST con:

- Ejecución basada en pila con marcos de llamada
- Asignador de memoria de montículo con seguimiento de bloques
- Sistema de instantáneas que captura el estado de ejecución después de cada sentencia
- Tipos de error específicos para diagnósticos claros

El código del intérprete está dividido en submódulos enfocados: `engine.rs` posee el ciclo principal y la API pública; la evaluación de operadores reside en `ops/`; el flujo de control de bucles en `loops.rs`; el flujo de control de salto (`return`, `switch`) en `jumps.rs`; y la serialización del montículo en `heap_serial.rs`.

### Modelo de memoria

- **Pila**: Variables locales, parámetros de funciones, direcciones de retorno
  - Espacio de direcciones: `0x0000_0004` y hacia arriba (IDs de variables secuenciales por marco)
- **Montículo**: Asignaciones dinámicas mediante `malloc`
  - Espacio de direcciones: `0x7fff_0000` y hacia arriba
  - Estrategia de asignación first-fit

Las dos regiones ocupan rangos de direcciones no superpuestos para que la TUI pueda distinguir punteros de pila y de montículo sin anotación de tipo, y la aritmética de punteros pueda verificarse en rango de manera eficiente.

### Depuración de viaje en el tiempo

El intérprete mantiene un historial de instantáneas de ejecución, cada una conteniendo:

- Estado completo de la pila
- Estado completo del montículo
- Salida de terminal
- Ubicación actual en el código fuente

Esto permite retroceder paso a paso a través de la ejecución hasta cualquier punto anterior.

## Optimizaciones de rendimiento

Las optimizaciones recientes incluyen:

- **Sugerencias Inline**: Funciones de camino caliente marcadas con `#[inline]`
- **Caché de campos**: Desplazamientos de campos de structs almacenados en caché para evitar recomputación
- **Hashing rápido**: `FxHashMap` utilizado para necesidades de hash no criptográficas

## Desarrollo

### Ejecutar pruebas

```bash
# Pruebas unitarias
cargo test --lib

# Pruebas de integración
cargo test --test '*'

# Todas las pruebas
cargo test
```

### Calidad del código

```bash
# Formatear código
cargo fmt

# Ejecutar linter
cargo clippy -- -D warnings

# Verificar compilación
cargo check
```

### Archivos de configuración

- `rustfmt.toml`: Reglas de formato de código
- `Cargo.toml`: Dependencias y configuración de compilación

## Limitaciones

Esto NO es un intérprete de C para producción:

- Subconjunto de C (sin preprocesador, typedefs, unions, enums, punteros a funciones)
- Sin optimización ni compilación JIT
- Biblioteca estándar limitada (solo funciones integradas)
- Sin E/S de archivos ni interacción con sistemas externos
- Tamaños de memoria fijos

## Licencia

Licencia MIT. Consulta el archivo `LICENSE.md` para más detalles.
