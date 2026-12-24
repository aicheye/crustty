//! Abstract Syntax Tree (AST) node definitions
//!
//! All types produced by the parser and consumed by the interpreter live here.
//! [`AstNode`] is the central enum covering both statements and expressions;
//! [`Program`] is the top-level container returned by the parse phase.

use std::fmt;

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
    Int,
    Char,
    Void,
    Struct(String), // Struct name
}

/// First character of the internal name of a struct without a tag. The rest is
/// its typedef name. `:` cannot appear in a C identifier.
pub(crate) const UNTAGGED: char = ':';

/// How a struct is written in C: `struct Node`, or `Point` for
/// `typedef struct { ... } Point`.
pub fn struct_label(name: &str) -> String {
    match name.strip_prefix(UNTAGGED) {
        Some(alias) => alias.to_string(),
        None => format!("struct {}", name),
    }
}

/// Type representation with const qualifier, pointers, and arrays
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Type {
    pub base: BaseType,
    pub is_const: bool,
    pub pointer_depth: usize, // 0 = not pointer, 1 = *, 2 = **, etc.
    /// Array dimensions, outermost first. A leading `None` is a pointer to the
    /// remaining dimensions, e.g. `[None, Some(3)]` is `int (*)[3]`.
    pub array_dims: Vec<Option<usize>>,
}

impl Type {
    /// Create a plain (non-const, non-pointer, non-array) type with the given base.
    pub fn new(base: BaseType) -> Self {
        Type {
            base,
            is_const: false,
            pointer_depth: 0,
            array_dims: Vec::new(),
        }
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

    /// True if the types are equal apart from `const`.
    pub fn same_as(&self, other: &Self) -> bool {
        self.base == other.base
            && self.pointer_depth == other.pointer_depth
            && self.array_dims == other.array_dims
    }

    /// Array-to-pointer conversion. Other types are returned unchanged.
    pub fn decay(mut self) -> Self {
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
        (self.pointer_depth > 0).then(|| Type {
            pointer_depth: self.pointer_depth - 1,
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
    /// assignable because the qualifier applies to the pointee.
    pub fn is_read_only(&self) -> bool {
        self.is_const && self.pointer_depth == 0 && !self.is_pointer()
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_const {
            write!(f, "const ")?;
        }
        match &self.base {
            BaseType::Int => write!(f, "int")?,
            BaseType::Char => write!(f, "char")?,
            BaseType::Void => write!(f, "void")?,
            BaseType::Struct(name) => write!(f, "{}", struct_label(name))?,
        }
        write!(f, "{}", "*".repeat(self.pointer_depth))?;
        for dim in &self.array_dims {
            match dim {
                Some(size) => write!(f, "[{}]", size)?,
                None => write!(f, "[]")?,
            }
        }
        Ok(())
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
    CharLiteral(i8, SourceLocation),
    StringLiteral(String, SourceLocation),
    /// Brace initializer: `{1, 2, 3}`
    InitList {
        items: Vec<AstNode>,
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
}

impl Program {
    /// Create an empty program with no top-level declarations.
    pub fn new() -> Self {
        Program::default()
    }
}
