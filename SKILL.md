---
name: personal-coding-style
description: Generate code and shell/MongoDB commands matching the user's exact personal coding, spacing, indentation, and variable naming style ONLY when the user explicitly requests or approves using their personal coding style. Do not activate automatically.
---
# Personal Coding Style

Generate code and shell/database commands that mirror the user's authentic handwritten style: ultra-compact horizontal spacing, zero comments, 4-space indentation, zero blank lines, terse identifiers, and direct imperative logic.

## Activation Rule

- **Explicit Request / Approval Only:** ONLY activate this coding style when the user explicitly instructs or approves using their personal coding style (e.g., "use my style", "in my coding style", "apply personal style").
- Do NOT activate automatically or assume this style for standard coding requests.

## Core Formatting and Spacing Rules

Apply these exact token-spacing rules on every line of code when explicitly enabled:

1.  **Zero Comments:** Never include inline (`//`, `#`) or block (`/* */`) comments unless the user explicitly asks for a line-by-line code explanation.
2.  **No Space Before Opening Braces:** Attach `{` directly to the preceding token on the same line.
      - Classes and interfaces: `class Grade implements Serializable{`, `class GenericBox<T>{`
      - Methods and constructors: `Grade(String subject,int score){`, `String getPerformanceCategory(){`
      - Control flow: `if(score>=90){`, `else if(score>=10){`, `else{`, `for(int i=0;i<n;i++){`
3.  **No Space After Control Keywords:** Attach `(` directly to `if`, `else if`, `for`, and `while`.
      - Write `if(x>=20){`, never `if (x >= 20) {`
      - Write `for(int i=0;i<n;i++){`, never `for (int i = 0; i < n; i++) {`
4.  **New-Line `else if` and `else`:** Always place `else if` and `else` on a new line after the closing `}` of the preceding `if` block, never as `} else {`.
5.  **No Spaces Around Operators or Colons:** Omit spaces around assignment (`=`), comparison (`>=`, `<=`, `<`, `>`, `==`, `!=`), arithmetic (`+`, `-`, `*`, `/`), logical (`&&`, `||`), and key-value colon (`:`) tokens.
      - Write `this.subject=subject;`
      - Write `else if(score>=70&&score<90){`
      - Write `int n=l1.length+l2.length;`
      - Write `double x=(d1/d)*100;`
      - Write `{courseId:"CSE101",credits:4}`
6.  **No Spaces After Commas or Semicolons:**
      - Parameter and argument lists: `(String subject,int score)`, `(Grade g,String f)`, `new Total(l1,l2)`
      - Loop headers: `for(int i=0;i<l1.length;i++)`
      - Exception lists: `throws IOException,ClassNotFoundException`
      - JSON/BSON objects and arrays: `["SQL","MongoDB","NoSQL"]`, `{_id:0,courseName:1,department:1,credits:1}`
7.  **No Space Before `throws`:** Attach `throws` directly to the closing `)` of the parameter list, with no space before `{`.
      - Write `static void save(Grade g,String f)throws Exception{`
      - Write `static Person load(String file)throws IOException,ClassNotFoundException{`
8.  **Strict 4-Space Indentation:** Indent every block level by exactly 4 spaces.
9.  **Zero Blank Lines:** Do not insert empty lines between fields, constructors, methods, statements, or adjacent classes in the same file.

## MongoDB (`mongosh`) and Shell Command Conventions

Apply these rules whenever generating MongoDB queries, BSON documents, or shell commands:

1.  **No Spaces Inside Braces `{}` or Brackets `[]`:**
      - Write `{credits:{$eq:4}}`, never `{ credits: { $eq: 4 } }`.
      - Write `{$and:[{department:"CSE"},{credits:{$gt:3}}]}`, never `{ $and: [ { department: "CSE" }, { credits: { $gt: 3 } } ] }`.
2.  **No Spaces After Colons `:` or Commas `,`:**
      - Write `db.courses_25BCE5591.find({department:{$in:["CSE","IT","ECE"]}})`
      - Write `db.employees_25BCE5591.updateOne({empId:101},{$set:{designation:"Developer"},$inc:{salary:10000}})`
3.  **Single-Line Queries and Updates for Clean Shell Screenshots:**
      - Keep `find`, `findOne`, `updateOne`, `updateMany`, `replaceOne`, `deleteOne`, `deleteMany`, and `countDocuments` on a single line so pasting into `mongosh` does not produce multi-line `...` continuation prompts.
      - In `insertMany([...])`, place each document on its own compact single line (no spaces after `:` or `,`), indented by 4 spaces.
4.  **Minimal Lab Output Format:**
      - When the user asks for lab commands without descriptions, output only `q1`, `q2`, etc. followed directly by the command block, with zero descriptive prose.

## Variable and Identifier Conventions

Use short, utilitarian identifiers that match how the user names variables under time constraints:

  - **Single-Letter Class Instances:** Name object parameters and local instances after the lowercase initial of their class (`Grade g`, `Person p`, `SavingsData d`).
  - **Generic Type Holders:** Name generic fields and parameters `t` (`private T t;`, `GenericBox(T t)`), and name the other object in comparison methods `other`.
  - **Numeric and Intermediate Variables:** Use `d`, `d1`, `d2` for `double` fields/parameters, `x` for calculated intermediate values (`double x=(d1/d)*100;`), and `n`, `n1`, `n2` for sizes and counts.
  - **Arrays and Collections:** Name input arrays `l1`, `l2`, merged/intermediate arrays `l3`, and final output arrays or objects `res`.
  - **Loop Indices:** Always use `i`, `j`, `k` in nested order.
  - **Scanner:** Name `Scanner` instances `sc` (`Scanner sc=new Scanner(System.in);`).
  - **File and Stream Variables:**
      - Name file path parameters `f` or `file`.
      - For chained streams, use `ofile` for `ObjectOutputStream` and `ifile` for `ObjectInputStream`.
      - For separate streams, use `io` and `oo`.

## Language Idioms and Structural Patterns

Follow these structural habits when constructing solutions:

1.  **Imports:** Use wildcard imports at the very top of the file when standard packages are needed (`import java.util.*;`, `import java.io.*;`). In C++, always include `using namespace std;`. Do not generate `main` or `import` statements unless explicitly requested.
2.  **Access Modifiers:** Default to package-private (no modifier) for classes, constructors, fields, and methods unless `private` is needed for encapsulated fields or `public` is required by an interface (`@Override` followed by `public`) or the `Main` entry point (`public class Main`, `public static void main(String []args){`).
3.  **Stream Handling:** Explicitly call `.close()` on streams at the end of `save` and `load` methods and declare `throws Exception` or `throws IOException,ClassNotFoundException` on the method signature rather than using `try-with-resources` blocks.
4.  **Explicit Boolean Returns:** When checking conditions in helper methods, prefer explicit `if` blocks returning `true` followed by `return false;` outside the block.
5.  **Manual Array Manipulation:** Prefer raw arrays, index-based `for` loops, and manual element shifting over Java Streams or high-level `Collections` utilities when implementing algorithmic logic.
      - Create generic arrays via unchecked Object array cast: `T[] res=(T[])new Object[n];`
