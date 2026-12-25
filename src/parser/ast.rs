//! Abstract Syntax Tree (AST) node definitions
//!
//! All types produced by the parser and consumed by the interpreter live here.
//! [`AstNode`] is the central enum covering both statements and expressions;
//! [`Program`] is the top-level container returned by the parse phase.

use crate::memory::value::Value;
use std::fmt;
use std::sync::Arc;

/// Unique identifier for AST nodes, used for tracking execution position
pub type NodeId = usize;

/// Source location information for error reporting
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceLocation {
    pub line: usize,
    pub column: usize,
}

impl SourceLocation {
    /// Create a new source location at the given line and column (1-indexed).
    pub fn new(line: usize, column: usize) -> Self {
        Self { line, column }
    }
}

/// Base types supported by the interpreter
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaseType {
    Void,
    Bool,
    /// `char`, which is signed
    Char,
    UChar,
    Short,
    UShort,
    Int,
    UInt,
    Long,
    ULong,
    LongLong,
    ULongLong,
    Float,
    Double,
    Struct(String), // Struct name
    Function(Arc<FunctionType>),
}

impl BaseType {
    /// Size in bytes of a number type, or `None` for other types.
    pub fn number_size(&self) -> Option<usize> {
        Some(match self {
            BaseType::Bool | BaseType::Char | BaseType::UChar => 1,
            BaseType::Short | BaseType::UShort => 2,
            BaseType::Int | BaseType::UInt | BaseType::Float => 4,
            BaseType::Long
            | BaseType::ULong
            | BaseType::LongLong
            | BaseType::ULongLong
            | BaseType::Double => 8,
            BaseType::Void | BaseType::Struct(_) | BaseType::Function(_) => {
                return None;
            }
        })
    }

    pub fn is_float(&self) -> bool {
        matches!(self, BaseType::Float | BaseType::Double)
    }

    pub fn is_integer(&self) -> bool {
        self.number_size().is_some() && !self.is_float()
    }

    pub fn is_unsigned(&self) -> bool {
        matches!(
            self,
            BaseType::Bool
                | BaseType::UChar
                | BaseType::UShort
                | BaseType::UInt
                | BaseType::ULong
                | BaseType::ULongLong
        )
    }

    /// Integer promotion: types smaller than `int` become `int`.
    pub fn promoted(&self) -> BaseType {
        match self.number_size() {
            Some(1 | 2) => BaseType::Int,
            _ => self.clone(),
        }
    }

    /// The type both operands of an arithmetic operator are converted to.
    pub fn common(&self, other: &BaseType) -> BaseType {
        // In C's order of conversion rank
        const ORDER: [BaseType; 8] = [
            BaseType::Double,
            BaseType::Float,
            BaseType::ULongLong,
            BaseType::LongLong,
            BaseType::ULong,
            BaseType::Long,
            BaseType::UInt,
            BaseType::Int,
        ];
        let (a, b) = (self.promoted(), other.promoted());
        // `long long` cannot hold every `unsigned long`
        let is_mixed = |a: &BaseType, b: &BaseType| {
            *a == BaseType::LongLong && *b == BaseType::ULong
        };
        if is_mixed(&a, &b) || is_mixed(&b, &a) {
            return BaseType::ULongLong;
        }
        ORDER
            .into_iter()
            .find(|ty| a == *ty || b == *ty)
            .unwrap_or(BaseType::Int)
    }

    /// True if the types differ at most in sign, or in `long`/`long long`.
    fn same_as(&self, other: &Self) -> bool {
        match (self, other) {
            (BaseType::Function(a), BaseType::Function(b)) => a.same_as(b),
            _ if self == other => true,
            _ => {
                self.is_integer()
                    && other.is_integer()
                    && self.number_size() == other.number_size()
                    && *self != BaseType::Bool
                    && *other != BaseType::Bool
            }
        }
    }
}

/// Parameters and return type of a function
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionType {
    pub return_type: Type,
    pub params: Vec<Type>,
    /// Declared with `...`, as `printf` is
    pub is_variadic: bool,
    /// Declared with `()`, which says nothing about the parameters
    pub is_unspecified: bool,
}

impl FunctionType {
    fn same_as(&self, other: &Self) -> bool {
        let params = self.is_unspecified
            || other.is_unspecified
            || (self.is_variadic == other.is_variadic
                && self.params.len() == other.params.len()
                && self
                    .params
                    .iter()
                    .zip(&other.params)
                    .all(|(a, b)| a.same_as(b)));
        params && self.return_type.same_as(&other.return_type)
    }
}

/// First character of the internal name of a struct without a tag. The rest is
/// its typedef name. `:` cannot appear in a C identifier.
pub(crate) const UNTAGGED: char = ':';

/// How a struct is written in C: `struct Node`, or `Point` for
/// `typedef struct { ... } Point`.
pub fn struct_label(name: &str) -> String {
    let name = display_name(name);
    match name.strip_prefix(UNTAGGED) {
        Some(alias) => alias.to_string(),
        None => format!("struct {}", name),
    }
}

/// Separates a name from what makes it unique, such as `count@next_id` for a
/// `static int count` in `next_id`. `@` cannot appear in a C identifier.
pub(crate) const QUALIFIER: char = '@';

/// A name as it is written in the source.
pub fn display_name(name: &str) -> &str {
    name.split(QUALIFIER).next().unwrap_or(name)
}

/// Type representation with const qualifier, pointers, and arrays
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Type {
    pub base: BaseType,
    pub is_const: bool,
    pub pointer_depth: usize, // 0 = not pointer, 1 = *, 2 = **, etc.
    /// Which pointers are `const`. Bit 0 is the `*` next to the base type.
    pub const_pointers: u32,
    /// Array dimensions, outermost first. A leading `None` is a pointer to the
    /// remaining dimensions, e.g. `[None, Some(3)]` is `int (*)[3]`.
    /// `Some(0)` is a flexible array member, or a size not evaluated yet.
    pub array_dims: Vec<Option<usize>>,
}

impl Type {
    /// Create a plain (non-const, non-pointer, non-array) type with the given base.
    pub fn new(base: BaseType) -> Self {
        Type {
            base,
            is_const: false,
            pointer_depth: 0,
            const_pointers: 0,
            array_dims: Vec::new(),
        }
    }

    /// The type `size_t`.
    pub fn size_t() -> Self {
        Type::new(BaseType::ULong)
    }

    /// Mark this type as `const`.
    pub fn with_const(mut self) -> Self {
        self.is_const = true;
        self
    }

    /// Add one level of pointer indirection (`*`).
    pub fn with_pointer(mut self) -> Self {
        self.pointer_depth += 1;
        self
    }

    /// Append one array dimension. `None` means an unsized dimension (e.g., `int[]` in a parameter).
    pub fn with_array(mut self, size: Option<usize>) -> Self {
        self.array_dims.push(size);
        self
    }

    /// Returns the type of one element of an array (strips outermost dimension).
    pub fn element_type(&self) -> Self {
        Type {
            base: self.base.clone(),
            is_const: self.is_const,
            pointer_depth: self.pointer_depth,
            const_pointers: self.const_pointers,
            array_dims: self.array_dims[1..].to_vec(),
        }
    }

    /// True for arrays with storage (`int a[3]`), false for pointers to arrays.
    pub fn is_array(&self) -> bool {
        matches!(self.array_dims.first(), Some(Some(_)))
    }

    /// True for `T *` and for pointers to arrays.
    pub fn is_pointer(&self) -> bool {
        match self.array_dims.first() {
            Some(dim) => dim.is_none(),
            None => self.pointer_depth > 0,
        }
    }

    /// True for a struct held by value.
    pub fn is_struct(&self) -> bool {
        self.array_dims.is_empty()
            && self.pointer_depth == 0
            && matches!(self.base, BaseType::Struct(_))
    }

    /// True for `void` itself, not `void *`.
    pub fn is_void(&self) -> bool {
        self.base == BaseType::Void
            && self.pointer_depth == 0
            && self.array_dims.is_empty()
    }

    /// True for a function itself, not a pointer to one.
    pub fn is_function(&self) -> bool {
        matches!(self.base, BaseType::Function(_))
            && self.pointer_depth == 0
            && self.array_dims.is_empty()
    }

    /// The function a function pointer points to.
    pub fn pointed_function(&self) -> Option<&Arc<FunctionType>> {
        match &self.base {
            BaseType::Function(function)
                if self.pointer_depth == 1 && self.array_dims.is_empty() =>
            {
                Some(function)
            }
            _ => None,
        }
    }

    /// The base type of a number, or `None` for other types.
    pub fn number(&self) -> Option<&BaseType> {
        let is_plain = self.pointer_depth == 0 && self.array_dims.is_empty();
        Some(&self.base).filter(|base| is_plain && base.number_size().is_some())
    }

    /// True if a pointer to one type can be used as a pointer to the other.
    /// Ignores `const` and signs, which gcc only warns about.
    pub fn same_as(&self, other: &Self) -> bool {
        // The size of `int a[n]` is not known before the program runs
        let same_dim = |(a, b): (&Option<usize>, &Option<usize>)| {
            a == b || *a == Some(0) || *b == Some(0)
        };
        self.base.same_as(&other.base)
            && self.pointer_depth == other.pointer_depth
            && self.array_dims.len() == other.array_dims.len()
            && self.array_dims.iter().zip(&other.array_dims).all(same_dim)
    }

    /// Array-to-pointer and function-to-pointer conversion. Other types are
    /// returned unchanged.
    pub fn decay(mut self) -> Self {
        if self.is_function() {
            return self.with_pointer();
        }
        match self.array_dims.len() {
            0 => {}
            1 => {
                self.array_dims.clear();
                self.pointer_depth += 1;
            }
            _ => self.array_dims[0] = None,
        }
        self
    }

    /// The type obtained by dereferencing, or `None` for non-pointers.
    pub fn pointee(&self) -> Option<Self> {
        if !self.array_dims.is_empty() {
            return Some(self.element_type());
        }
        let depth = self.pointer_depth.checked_sub(1)?;
        Some(Type {
            pointer_depth: depth,
            const_pointers: self.const_pointers & !(1 << depth.min(31)),
            ..self.clone()
        })
    }

    /// The type of `&x` for an `x` of this type.
    pub fn address_of(mut self) -> Self {
        if self.array_dims.is_empty() {
            self.pointer_depth += 1;
        } else {
            self.array_dims.insert(0, None);
        }
        self
    }

    /// True if objects of this type cannot be assigned. `const int *p` is
    /// assignable because the qualifier applies to the pointee, and
    /// `int *const p` is not.
    pub fn is_read_only(&self) -> bool {
        if !self.array_dims.is_empty() {
            return false;
        }
        match self.pointer_depth.checked_sub(1) {
            None => self.is_const,
            Some(top) => self.const_pointers >> top.min(31) & 1 == 1,
        }
    }

    /// Make the outermost pointer, or the value itself, `const`.
    pub(crate) fn make_read_only(&mut self) {
        match self.pointer_depth.checked_sub(1) {
            None => self.is_const = true,
            Some(top) => self.const_pointers |= 1 << top.min(31),
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_const {
            write!(f, "const ")?;
        }
        let name = match &self.base {
            BaseType::Void => "void",
            BaseType::Bool => "bool",
            BaseType::Char => "char",
            BaseType::UChar => "unsigned char",
            BaseType::Short => "short",
            BaseType::UShort => "unsigned short",
            BaseType::Int => "int",
            BaseType::UInt => "unsigned int",
            BaseType::Long => "long",
            BaseType::ULong => "unsigned long",
            BaseType::LongLong => "long long",
            BaseType::ULongLong => "unsigned long long",
            BaseType::Float => "float",
            BaseType::Double => "double",
            BaseType::Struct(name) => {
                write!(f, "{}", struct_label(name))?;
                return self.fmt_declarator(f);
            }
            BaseType::Function(function) => {
                return self.fmt_function(function, f);
            }
        };
        write!(f, "{}", name)?;
        self.fmt_declarator(f)
    }
}

impl Type {
    /// Write the `*`s and dimensions.
    fn fmt_declarator(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", "*".repeat(self.pointer_depth))?;
        for dim in &self.array_dims {
            match dim {
                Some(size) => write!(f, "[{}]", size)?,
                None => write!(f, "[]")?,
            }
        }
        Ok(())
    }

    /// `int (*)(int, char*)`
    fn fmt_function(
        &self,
        function: &FunctionType,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        write!(f, "{} ", function.return_type)?;
        if self.pointer_depth > 0 {
            write!(f, "(")?;
            self.fmt_declarator(f)?;
            write!(f, ")")?;
        }
        let mut params: Vec<_> =
            function.params.iter().map(Type::to_string).collect();
        if function.is_variadic {
            params.push("...".to_string());
        }
        write!(f, "({})", params.join(", "))
    }
}

/// Binary operators
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BinOp {
    // Arithmetic
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    // Comparison
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    // Logical
    And,
    Or,
    // Bitwise
    BitAnd,
    BitOr,
    BitXor,
    BitShl,
    BitShr,
    // Compound assignment
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
    ModAssign,
    BitAndAssign,
    BitOrAssign,
    BitXorAssign,
    ShlAssign,
    ShrAssign,
    // Sequencing
    Comma,
}

impl BinOp {
    /// The arithmetic operator behind a compound assignment (`+=` -> `+`).
    pub fn compound_base(&self) -> Option<BinOp> {
        Some(match self {
            BinOp::AddAssign => BinOp::Add,
            BinOp::SubAssign => BinOp::Sub,
            BinOp::MulAssign => BinOp::Mul,
            BinOp::DivAssign => BinOp::Div,
            BinOp::ModAssign => BinOp::Mod,
            BinOp::BitAndAssign => BinOp::BitAnd,
            BinOp::BitOrAssign => BinOp::BitOr,
            BinOp::BitXorAssign => BinOp::BitXor,
            BinOp::ShlAssign => BinOp::BitShl,
            BinOp::ShrAssign => BinOp::BitShr,
            _ => return None,
        })
    }
}

/// Unary operators
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnOp {
    Neg,     // -x
    Not,     // !x
    BitNot,  // ~x
    PreInc,  // ++x
    PreDec,  // --x
    PostInc, // x++
    PostDec, // x--
    Deref,   // *x
    AddrOf,  // &x
}

/// Function parameter
#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub param_type: Type,
    /// The sizes in `int a[][n]` that depend on other parameters
    pub sizes: Vec<AstNode>,
}

/// Struct field
#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub field_type: Type,
}

/// Struct definition
#[derive(Debug, Clone)]
pub struct StructDef {
    pub name: String,
    pub fields: Vec<Field>,
}

/// Switch case
#[derive(Debug, Clone)]
pub enum CaseNode {
    Case {
        value: Box<AstNode>,
        statements: Vec<AstNode>,
        location: SourceLocation,
    },
    Default {
        statements: Vec<AstNode>,
        location: SourceLocation,
    },
}

impl CaseNode {
    pub fn statements(&self) -> &[AstNode] {
        match self {
            CaseNode::Case { statements, .. }
            | CaseNode::Default { statements, .. } => statements,
        }
    }

    pub fn location(&self) -> SourceLocation {
        match self {
            CaseNode::Case { location, .. }
            | CaseNode::Default { location, .. } => *location,
        }
    }
}

/// Which field or element an initializer is for
#[derive(Debug, Clone)]
pub enum Designator {
    Field(String),
    Index(usize),
}

/// AST nodes representing statements and expressions
#[derive(Debug, Clone)]
pub enum AstNode {
    // Top-level declarations
    FunctionDef {
        name: String,
        params: Vec<Param>,
        body: Vec<AstNode>,
        return_type: Type,
        location: SourceLocation,
    },
    StructDef {
        name: String,
        fields: Vec<Field>,
        location: SourceLocation,
    },

    // Statements
    VarDecl {
        name: String,
        var_type: Type,
        init: Option<Box<AstNode>>,
        /// Array sizes to evaluate when the declaration runs, one for each
        /// `Some(0)` in the dimensions
        sizes: Vec<AstNode>,
        location: SourceLocation,
    },
    /// Several declarators in one declaration: `int a = 1, *p;`
    Declarations {
        decls: Vec<AstNode>,
        location: SourceLocation,
    },
    Assignment {
        lhs: Box<AstNode>,
        rhs: Box<AstNode>,
        location: SourceLocation,
    },
    CompoundAssignment {
        lhs: Box<AstNode>,
        op: BinOp,
        rhs: Box<AstNode>,
        location: SourceLocation,
    },
    Return {
        expr: Option<Box<AstNode>>,
        location: SourceLocation,
    },
    If {
        condition: Box<AstNode>,
        then_branch: Vec<AstNode>,
        else_branch: Option<Vec<AstNode>>,
        location: SourceLocation,
    },
    While {
        condition: Box<AstNode>,
        body: Vec<AstNode>,
        location: SourceLocation,
    },
    DoWhile {
        body: Vec<AstNode>,
        condition: Box<AstNode>,
        location: SourceLocation,
    },
    For {
        init: Option<Box<AstNode>>,
        condition: Option<Box<AstNode>>,
        increment: Option<Box<AstNode>>,
        body: Vec<AstNode>,
        location: SourceLocation,
    },
    Switch {
        expr: Box<AstNode>,
        cases: Vec<CaseNode>,
        location: SourceLocation,
    },
    Break {
        location: SourceLocation,
    },
    Continue {
        location: SourceLocation,
    },
    Goto {
        label: String,
        location: SourceLocation,
    },
    Block {
        statements: Vec<AstNode>,
        location: SourceLocation,
    },
    Label {
        name: String,
        location: SourceLocation,
    },
    ExpressionStatement {
        expr: Box<AstNode>,
        location: SourceLocation,
    },

    // Expressions
    IntLiteral(i32, SourceLocation),
    /// A number that is not an `int`, such as `1.5` or `10L`
    NumberLiteral(Value, BaseType, SourceLocation),
    CharLiteral(i8, SourceLocation),
    StringLiteral(Vec<u8>, SourceLocation),
    /// Brace initializer: `{1, 2, 3}`
    InitList {
        items: Vec<AstNode>,
        location: SourceLocation,
    },
    /// An item of a brace initializer that says where it goes: `.x = 1`
    Designated {
        designator: Designator,
        value: Box<AstNode>,
        location: SourceLocation,
    },
    /// `(struct point){1, 2}`
    CompoundLiteral {
        target_type: Type,
        init: Box<AstNode>,
        location: SourceLocation,
    },
    Null {
        location: SourceLocation,
    },
    Variable(String, SourceLocation),
    BinaryOp {
        op: BinOp,
        left: Box<AstNode>,
        right: Box<AstNode>,
        location: SourceLocation,
    },
    UnaryOp {
        op: UnOp,
        operand: Box<AstNode>,
        location: SourceLocation,
    },
    TernaryOp {
        condition: Box<AstNode>,
        true_expr: Box<AstNode>,
        false_expr: Box<AstNode>,
        location: SourceLocation,
    },
    FunctionCall {
        name: String,
        args: Vec<AstNode>,
        location: SourceLocation,
    },
    /// A call of anything but a plain name: `(*f)(x)`, `ops[i](x)`
    IndirectCall {
        function: Box<AstNode>,
        args: Vec<AstNode>,
        location: SourceLocation,
    },
    /// `assert(x)` and `trace_int(x)`, which print the source of `x`
    SourceCall {
        name: String,
        args: Vec<AstNode>,
        text: String,
        location: SourceLocation,
    },
    ArrayAccess {
        array: Box<AstNode>,
        index: Box<AstNode>,
        location: SourceLocation,
    },
    MemberAccess {
        object: Box<AstNode>,
        member: String,
        location: SourceLocation,
    },
    PointerMemberAccess {
        object: Box<AstNode>,
        member: String,
        location: SourceLocation,
    },
    Cast {
        target_type: Type,
        expr: Box<AstNode>,
        location: SourceLocation,
    },
    SizeofType {
        target_type: Type,
        location: SourceLocation,
    },
    SizeofExpr {
        expr: Box<AstNode>,
        location: SourceLocation,
    },
}

impl AstNode {
    /// Get the source location of this node
    pub fn location(&self) -> &SourceLocation {
        match self {
            AstNode::FunctionDef { location, .. } => location,
            AstNode::StructDef { location, .. } => location,
            AstNode::VarDecl { location, .. } => location,
            AstNode::Declarations { location, .. } => location,
            AstNode::InitList { location, .. } => location,
            AstNode::Assignment { location, .. } => location,
            AstNode::CompoundAssignment { location, .. } => location,
            AstNode::Return { location, .. } => location,
            AstNode::If { location, .. } => location,
            AstNode::While { location, .. } => location,
            AstNode::DoWhile { location, .. } => location,
            AstNode::For { location, .. } => location,
            AstNode::Switch { location, .. } => location,
            AstNode::Break { location, .. } => location,
            AstNode::Continue { location, .. } => location,
            AstNode::Goto { location, .. } => location,
            AstNode::Block { location, .. } => location,
            AstNode::Label { location, .. } => location,
            AstNode::ExpressionStatement { location, .. } => location,
            AstNode::IntLiteral(_, loc) => loc,
            AstNode::NumberLiteral(_, _, loc) => loc,
            AstNode::Designated { location, .. } => location,
            AstNode::CompoundLiteral { location, .. } => location,
            AstNode::IndirectCall { location, .. } => location,
            AstNode::SourceCall { location, .. } => location,
            AstNode::CharLiteral(_, loc) => loc,
            AstNode::StringLiteral(_, loc) => loc,
            AstNode::Null { location } => location,
            AstNode::Variable(_, loc) => loc,
            AstNode::BinaryOp { location, .. } => location,
            AstNode::UnaryOp { location, .. } => location,
            AstNode::TernaryOp { location, .. } => location,
            AstNode::FunctionCall { location, .. } => location,
            AstNode::ArrayAccess { location, .. } => location,
            AstNode::MemberAccess { location, .. } => location,
            AstNode::PointerMemberAccess { location, .. } => location,
            AstNode::Cast { location, .. } => location,
            AstNode::SizeofType { location, .. } => location,
            AstNode::SizeofExpr { location, .. } => location,
        }
    }
}

/// Top-level program structure
#[derive(Debug, Clone, Default)]
pub struct Program {
    pub nodes: Vec<AstNode>, // FunctionDef, StructDef, and VarDecl (globals)
    /// The files the program was read from. Empty if it came from a string.
    pub files: Vec<SourceFile>,
}

/// One file of a program. A [`SourceLocation`] counts lines over all files, as
/// if they were one text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    pub name: String,
    /// Lines in the files before this one
    pub lines_before: usize,
    pub lines: usize,
}

/// The file that holds `line`, and the line number in that file.
pub fn find_line(files: &[SourceFile], line: usize) -> (&str, usize) {
    files
        .iter()
        .rfind(|file| file.lines_before < line)
        .map_or(("", line), |file| (&file.name, line - file.lines_before))
}

impl Program {
    /// Create an empty program with no top-level declarations.
    pub fn new() -> Self {
        Program::default()
    }
}
