use obselete::lexer::tokenize;
use obselete::parser::Parser;

#[test]
fn parses_original_obselete_syntax() {
    let src = r#"
        compute :: (cap: @FsCap, x: quant) => quant {
            count :~ x;
            limit := 10;
            @handle := cap;
            handle >> lethes;
            out count + limit;
        }
    "#;
    let tokens = tokenize(src).expect("lexing failed");
    let mut parser = Parser::new(&tokens);
    let program = parser.parse_program().expect("parsing failed");
    assert_eq!(program.items.len(), 1);
}
