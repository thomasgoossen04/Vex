" Vim syntax file
" Language: Vex (.vx)

if exists('b:current_syntax')
  finish
endif

syn keyword vexTodo TODO FIXME XXX NOTE SAFETY contained
syn match   vexLineComment /\/\/.*$/ contains=vexTodo,@Spell
syn region  vexBlockComment start=/\/\*/ end=/\*\// contains=vexTodo,@Spell

syn region  vexString start=/"/ skip=/\\./ end=/"/ oneline contains=vexEscape
syn match   vexChar   /'\([^'\\]\|\\.\)'/ contains=vexEscape
syn match   vexEscape /\\['"\\nrt0]\|\\x[0-9a-fA-F]\{2}/ contained

syn match   vexNumber /\<\(0x[0-9a-fA-F_]\+\|0b[01_]\+\|[0-9][0-9_]*\(\.[0-9][0-9_]*\([eE][+-]\?[0-9_]\+\)\?\)\?\)\>/

syn match   vexAttribute /@[A-Za-z_][A-Za-z0-9_]*/

syn keyword vexModule      module import as pub
syn keyword vexDeclaration struct enum distinct interface attribute test context
syn keyword vexModifier    mut var
syn keyword vexStatement   return break continue defer errdefer with spawn scope try catch
syn keyword vexConditional if else match
syn keyword vexRepeat      while for in parallel reduce
syn keyword vexBuiltin     assert assert_eq
syn keyword vexBoolean     true false
syn keyword vexConstant    null
syn keyword vexSelf        self ctx

syn keyword vexType
      \ void bool char string
      \ int uint i8 i16 i32 i64 u8 byte u16 u32 u64 usize isize
      \ f32 float f64 double
      \ Arena atomic Mutex Job

syn match   vexUserType /\<[A-Z][A-Za-z0-9_]*\>/
syn match   vexFunction /\<\([a-z_][A-Za-z0-9_]*\)\ze\s*\(<[^>]\+>\)\?\s*(/
syn match   vexNullable /?/
syn match   vexOperator /\(==\|!=\|<=\|>=\|<<=\|>>=\|<<\|>>\|&&\|||\|??\|=>\|+=\|-=\|\*=\|\/=\|%=\|&=\||=\|\^=\|\.\.\)/

hi def link vexTodo         Todo
hi def link vexLineComment  Comment
hi def link vexBlockComment Comment
hi def link vexString       String
hi def link vexChar         Character
hi def link vexEscape       SpecialChar
hi def link vexNumber       Number
hi def link vexAttribute    PreProc
hi def link vexModule       Include
hi def link vexDeclaration  Structure
hi def link vexModifier     StorageClass
hi def link vexStatement    Statement
hi def link vexConditional  Conditional
hi def link vexRepeat       Repeat
hi def link vexBuiltin      Keyword
hi def link vexBoolean      Boolean
hi def link vexConstant     Constant
hi def link vexSelf         Identifier
hi def link vexType         Type
hi def link vexUserType     Type
hi def link vexFunction     Function
hi def link vexNullable     Special
hi def link vexOperator     Operator

let b:current_syntax = 'vex'
