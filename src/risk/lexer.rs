use super::RiskReason;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Token {
    Word(String),
    Operator(String),
}

pub(super) fn lex(input: &str) -> Result<Vec<Token>, RiskReason> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut chars = input.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            value if value.is_whitespace() => push_word(&mut tokens, &mut word),
            '\'' => {
                let mut closed = false;
                for value in chars.by_ref() {
                    if value == '\'' {
                        closed = true;
                        break;
                    }
                    word.push(value);
                }
                if !closed {
                    return Err(RiskReason::UnterminatedSingleQuote);
                }
            }
            '"' => {
                let mut closed = false;
                while let Some(value) = chars.next() {
                    match value {
                        '"' => {
                            closed = true;
                            break;
                        }
                        '\\' => {
                            let Some(escaped) = chars.next() else {
                                return Err(RiskReason::DanglingEscape);
                            };
                            word.push(escaped);
                        }
                        '$' | '`' => {
                            return Err(RiskReason::DynamicExpansion);
                        }
                        _ => word.push(value),
                    }
                }
                if !closed {
                    return Err(RiskReason::UnterminatedDoubleQuote);
                }
            }
            '\\' => {
                let Some(escaped) = chars.next() else {
                    return Err(RiskReason::DanglingEscape);
                };
                word.push(escaped);
            }
            '$' | '`' => {
                return Err(RiskReason::DynamicExpansion);
            }
            '&' | '|' | '>' | '<' => {
                push_word(&mut tokens, &mut word);
                let operator = if chars.peek() == Some(&character) {
                    chars.next();
                    format!("{character}{character}")
                } else if matches!(character, '<' | '>') && chars.peek() == Some(&'(') {
                    chars.next();
                    format!("{character}(")
                } else {
                    character.to_string()
                };
                tokens.push(Token::Operator(operator));
            }
            ';' | '(' | ')' => {
                push_word(&mut tokens, &mut word);
                tokens.push(Token::Operator(character.to_string()));
            }
            value if value.is_control() => {
                return Err(RiskReason::ForbiddenControlCharacter);
            }
            value => word.push(value),
        }
    }
    push_word(&mut tokens, &mut word);
    if tokens.is_empty() {
        return Err(RiskReason::EmptyCommand);
    }
    Ok(tokens)
}

fn push_word(tokens: &mut Vec<Token>, word: &mut String) {
    if !word.is_empty() {
        tokens.push(Token::Word(std::mem::take(word)));
    }
}
