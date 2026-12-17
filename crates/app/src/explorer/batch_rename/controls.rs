use super::*;
pub(super) fn default_rules() -> Vec<Rule> {
    vec![
        Rule::Replace {
            find: String::new(),
            replace: String::new(),
            regex: true,
            ignore_case: false,
            scope: NameScope::Whole,
            nth: 0,
        },
        Rule::Affix {
            prefix: String::new(),
            suffix: String::new(),
        },
        Rule::Number {
            start: 1,
            step: 1,
            digits: 3,
            separator: "-".into(),
            position: Position::Prefix,
            style: NumberStyle::Digits,
            order: NumberOrder::View,
        },
        Rule::Case {
            mode: CaseMode::Lower,
            scope: NameScope::Stem,
        },
        Rule::Extension {
            mode: ExtensionMode::Lower,
            new_extension: String::new(),
        },
        Rule::Date {
            format: DateFormat::Dashed,
            source: DateSource::Today,
            position: Position::Prefix,
            separator: "_".into(),
        },
        Rule::Template {
            template: "###-*".into(),
            start: 1,
            digits: 3,
            style: NumberStyle::Digits,
            order: NumberOrder::View,
        },
        Rule::Remove {
            at: 1,
            count: 1,
            from: RemoveFrom::Left,
        },
    ]
}
pub(super) fn title(rule: &Rule) -> String {
    match rule {
        Rule::Replace { .. } => t!("batch.add_replace"),
        Rule::Affix { .. } => t!("batch.add_affix"),
        Rule::Number { .. } => t!("batch.add_number"),
        Rule::Case { .. } => t!("batch.add_case"),
        Rule::Extension { .. } => t!("batch.add_extension"),
        Rule::Date { .. } => t!("batch.add_date"),
        Rule::Template { .. } => t!("batch.add_template"),
        Rule::Remove { .. } => t!("batch.add_remove"),
    }
    .into_owned()
}
type Editor = (String, String, fn(&mut Rule, String) -> bool);
pub(super) fn fields(rule: &Rule) -> Vec<Editor> {
    // String::from_str is infallible. Invalid numeric input blocks Apply while being edited.
    macro_rules! inputs {
        ($kind:ident, $($field:ident => $label:literal),+) => {{
            let Rule::$kind{$($field,)+..}=rule else{unreachable!()};
            vec![$((t!($label).into_owned(),$field.to_string(),|r,value|{
                let Rule::$kind{$field,..}=r else{return false};
                value.parse().map(|v|*$field=v).is_ok()
            })),+]
        }};
    }
    match rule {
        Rule::Replace { .. } => {
            inputs!(Replace,find=>"batch.find",replace=>"batch.replace",nth=>"batch.nth")
        }
        Rule::Affix { .. } => inputs!(Affix,prefix=>"batch.prefix",suffix=>"batch.suffix"),
        Rule::Number { .. } => {
            inputs!(Number,start=>"batch.start",step=>"batch.step",digits=>"batch.digits",separator=>"batch.separator")
        }
        Rule::Template { .. } => {
            inputs!(Template,template=>"batch.template",start=>"batch.start",digits=>"batch.digits")
        }
        Rule::Date { .. } => inputs!(Date,separator=>"batch.separator"),
        Rule::Extension { .. } => inputs!(Extension,new_extension=>"batch.new_ext"),
        Rule::Remove { .. } => inputs!(Remove,at=>"batch.at",count=>"batch.count"),
        Rule::Case { .. } => vec![],
    }
}
type Switch = (String, fn(&mut Rule));
pub(super) fn switches(rule: &Rule) -> Vec<Switch> {
    let mut out = Vec::<Switch>::new();
    macro_rules! pick{
        ($kind:ident,$field:ident,$($value:path => $label:expr),+)=>{{
            if let Rule::$kind{$field,..}=rule{
                let text=match *$field{$($value=>$label.to_string(),)+};
                out.push((text,|r|if let Rule::$kind{$field,..}=r{
                    let values=[$($value),+];
                    let index=values.iter().position(|v|v==$field).unwrap_or_default();
                    *$field=values[(index+1)%values.len()];
                }));
            }
        }}
    }
    if let Rule::Replace {
        regex, ignore_case, ..
    } = rule
    {
        out.push((
            format!("{} {}", if *regex { "✓" } else { "○" }, t!("batch.regex")),
            |r| {
                if let Rule::Replace { regex, .. } = r {
                    *regex = !*regex;
                }
            },
        ));
        out.push((
            format!(
                "{} {}",
                if *ignore_case { "✓" } else { "○" },
                t!("batch.ignore_case")
            ),
            |r| {
                if let Rule::Replace { ignore_case, .. } = r {
                    *ignore_case = !*ignore_case;
                }
            },
        ));
    }
    pick!(Replace,scope,NameScope::Whole=>t!("batch.whole"),NameScope::Stem=>t!("batch.stem"),NameScope::Extension=>t!("batch.ext"));
    pick!(Case,mode,CaseMode::Lower=>t!("batch.lower"),CaseMode::Upper=>t!("batch.upper"),CaseMode::Title=>t!("batch.title_case"),CaseMode::Sentence=>t!("batch.sentence"));
    pick!(Case,scope,NameScope::Stem=>t!("batch.stem"),NameScope::Extension=>t!("batch.ext"),NameScope::Whole=>t!("batch.whole"));
    pick!(Extension,mode,ExtensionMode::Lower=>t!("batch.lower"),ExtensionMode::Set=>t!("batch.set"),ExtensionMode::Remove=>t!("batch.strip"));
    pick!(Date,source,DateSource::Today=>t!("batch.today"),DateSource::Modified=>t!("batch.modified"),DateSource::Created=>t!("batch.created"));
    pick!(Date,format,DateFormat::Dashed=>"YYYY-MM-DD",DateFormat::Dotted=>"YYYY.MM",DateFormat::Compact=>"YYYYMMDD");
    pick!(Date,position,Position::Prefix=>t!("batch.prefix"),Position::Suffix=>t!("batch.suffix"));
    pick!(Number,position,Position::Prefix=>t!("batch.prefix"),Position::Suffix=>t!("batch.suffix"));
    pick!(Remove,from,RemoveFrom::Left=>t!("batch.from_left"),RemoveFrom::Right=>t!("batch.from_right"));
    macro_rules! numbering{
        ($kind:ident)=>{{
            pick!($kind,style,NumberStyle::Digits=>"123",NumberStyle::LowerLetters=>"a–z",NumberStyle::UpperLetters=>"A–Z");
            pick!($kind,order,NumberOrder::View=>t!("batch.view"),NumberOrder::Modified=>t!("batch.modified"));
        }}
    }
    numbering!(Number);
    numbering!(Template);
    out
}
