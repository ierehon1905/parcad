//! What a STEP file says of itself and its bodies, read off its text by a
//! reader of our own: OCCT's would vouch for OCCT's writer, and it accepts
//! text ISO 10303-21 does not allow.

use anyhow::{bail, ensure, Context, Result};
use std::collections::{BTreeMap, HashMap};

/// A file's header fields, its products and what they look like.
#[derive(Debug, PartialEq)]
pub struct StepText {
    pub description: Vec<String>,
    pub file: String,
    pub time: String,
    pub author: Vec<String>,
    pub organization: Vec<String>,
    pub system: String,
    /// The product the others are placed in, where there is one.
    pub assembly: Option<String>,
    /// Each product with geometry of its own, in the file's order.
    pub bodies: Vec<StepBody>,
    /// What each placing of a product in the assembly is called.
    pub placed: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub struct StepBody {
    pub name: String,
    /// The colour of each solid or surface it holds.
    pub colours: Vec<Option<[u8; 3]>>,
}

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Entity(u64),
    Text(String),
    Number(f64),
    List(Vec<Value>),
    Word(String),
}

impl Value {
    fn entity(&self) -> Option<u64> {
        if let Value::Entity(id) = self { Some(*id) } else { None }
    }

    fn text(&self) -> Result<String> {
        if let Value::Text(text) = self { Ok(text.clone()) } else { bail!("{self:?} where a string goes") }
    }

    fn list(&self) -> Result<&[Value]> {
        if let Value::List(values) = self { Ok(values) } else { bail!("{self:?} where a list goes") }
    }

    fn texts(&self) -> Result<Vec<String>> {
        self.list()?.iter().map(Value::text).collect()
    }
}

/// One record: its keyword and its parameters. A complex one has no keyword,
/// and each of its parts as a word and a list.
type Record = (String, Vec<Value>);

struct Reader<'a> {
    rest: &'a str,
}

impl Reader<'_> {
    fn skip_space(&mut self) {
        self.rest = self.rest.trim_start();
        while let Some(comment) = self.rest.strip_prefix("/*") {
            self.rest = comment.split_once("*/").map_or("", |(_, after)| after).trim_start();
        }
    }

    fn takes(&mut self, token: &str) -> bool {
        self.skip_space();
        let after = self.rest.strip_prefix(token);
        self.rest = after.unwrap_or(self.rest);
        after.is_some()
    }

    fn expect(&mut self, token: &str) -> Result<()> {
        ensure!(self.takes(token), "no {token:?} at {:?}", self.rest.chars().take(40).collect::<String>());
        Ok(())
    }

    fn while_one_of(&mut self, belongs: impl Fn(char) -> bool) -> String {
        let end = self.rest.find(|c| !belongs(c)).unwrap_or(self.rest.len());
        let (taken, rest) = self.rest.split_at(end);
        self.rest = rest;
        taken.to_owned()
    }

    fn string(&mut self) -> Result<String> {
        let mut raw = String::new();
        loop {
            let (run, rest) = self.rest.split_once('\'').context("a string with no end")?;
            raw.push_str(run);
            self.rest = rest;
            if !self.rest.starts_with('\'') {
                return decoded(&raw);
            }
            raw.push('\'');
            self.rest = &self.rest[1..];
        }
    }

    fn list(&mut self) -> Result<Vec<Value>> {
        let mut values = Vec::new();
        while !self.takes(")") {
            values.push(self.value()?);
            self.takes(",");
        }
        Ok(values)
    }

    fn value(&mut self) -> Result<Value> {
        if self.takes("#") {
            return Ok(Value::Entity(self.while_one_of(|c| c.is_ascii_digit()).parse()?));
        }
        if self.takes("'") {
            return Ok(Value::Text(self.string()?));
        }
        if self.takes("(") {
            return Ok(Value::List(self.list()?));
        }
        let word = self.while_one_of(|c| c.is_ascii_alphanumeric() || "+-._$*".contains(c));
        ensure!(!word.is_empty(), "nothing to read at {:?}", self.rest.chars().take(40).collect::<String>());
        Ok(word.parse().map_or(Value::Word(word), Value::Number))
    }

    fn record(&mut self) -> Result<Record> {
        self.skip_space();
        let keyword = self.while_one_of(|c| c.is_ascii_alphanumeric() || c == '_');
        self.expect("(")?;
        let values = self.list()?;
        self.expect(";")?;
        Ok((keyword, values))
    }
}

/// The text a string between quotes stands for. ISO 10303-21, 6.4.3: nothing
/// outside the basic alphabet may be in one, and a line may end inside it.
fn decoded(raw: &str) -> Result<String> {
    let mut text = String::new();
    let mut rest = raw;
    while let Some(c) = rest.chars().next() {
        let wide = [("\\X2\\", 4), ("\\X4\\", 8)].into_iter().find_map(|(start, digits)| Some((rest.strip_prefix(start)?, digits)));
        if let Some((codes, digits)) = wide {
            let (codes, after) = codes.split_once("\\X0\\").context("a \\X2\\ with no \\X0\\")?;
            let codes = codes.replace('\n', "");
            ensure!(!codes.is_empty() && codes.len() % digits == 0 && codes.is_ascii(), "{codes:?} is not whole characters");
            for at in (0..codes.len()).step_by(digits) {
                let code = u32::from_str_radix(&codes[at..at + digits], 16)?;
                text.push(char::from_u32(code).with_context(|| format!("{code:X} is no character"))?);
            }
            rest = after;
            continue;
        }
        rest = &rest[c.len_utf8()..];
        match c {
            '\n' => {}
            '\\' => {
                rest = rest.strip_prefix('\\').with_context(|| format!("a lone backslash in {raw:?}"))?;
                text.push('\\');
            }
            ' '..='~' => text.push(c),
            _ => bail!("{c:?} written as it is, which the standard's alphabet does not have"),
        }
    }
    Ok(text)
}

/// Read the file `text` is the whole of.
pub fn read(text: &str) -> Result<StepText> {
    let mut reader = Reader { rest: text };
    reader.expect("ISO-10303-21;")?;
    reader.expect("HEADER;")?;
    let mut header = HashMap::new();
    while !reader.takes("ENDSEC;") {
        let (keyword, values) = reader.record()?;
        header.insert(keyword, values);
    }
    reader.expect("DATA;")?;
    let mut records: BTreeMap<u64, Record> = BTreeMap::new();
    while !reader.takes("ENDSEC;") {
        reader.expect("#")?;
        let id = reader.while_one_of(|c| c.is_ascii_digit()).parse()?;
        reader.expect("=")?;
        records.insert(id, reader.record()?);
    }

    let of = |id: Option<u64>, keyword: &str| -> Result<&[Value]> {
        let (found, values) = id.and_then(|id| records.get(&id)).with_context(|| format!("no {keyword} where one is referred to"))?;
        ensure!(found == keyword, "a {found} where a {keyword} goes");
        Ok(values)
    };
    let all = |keyword: &'static str| records.values().filter(move |(found, _)| found == keyword).map(|(_, values)| values);

    let mut colours = HashMap::new();
    for styled in all("STYLED_ITEM") {
        let item = styled.get(2).and_then(Value::entity).context("a style on nothing")?;
        ensure!(colours.insert(item, colour_under(&records, &styled[1])).is_none(), "#{item} is styled twice");
    }

    let mut assembly = None;
    let mut bodies = Vec::new();
    for defined in all("SHAPE_DEFINITION_REPRESENTATION") {
        let shape = of(defined[0].entity(), "PRODUCT_DEFINITION_SHAPE")?;
        let definition = of(shape[2].entity(), "PRODUCT_DEFINITION")?;
        let formation = of(definition[2].entity(), "PRODUCT_DEFINITION_FORMATION")?;
        let name = of(formation[2].entity(), "PRODUCT")?[1].text()?;
        let (_, geometry) = defined[1].entity().and_then(|id| records.get(&id)).context("a product with no representation")?;
        let items: Vec<u64> = geometry[1].list()?.iter().filter_map(Value::entity).filter(|id| records[id].0 != "AXIS2_PLACEMENT_3D").collect();
        if items.is_empty() {
            ensure!(assembly.replace(name).is_none(), "two products with no geometry");
            continue;
        }
        for item in &items {
            let called = records[item].1[0].text()?;
            ensure!(called == name, "#{item} is called {called:?} in the product {name:?}");
        }
        bodies.push(StepBody { name, colours: items.iter().map(|item| colours.remove(item).flatten()).collect() });
    }
    ensure!(colours.is_empty(), "{} styles on what is no product's", colours.len());

    let file = header.get("FILE_NAME").context("no FILE_NAME")?;
    ensure!(file.len() == 7, "FILE_NAME has {} fields of 7", file.len());
    Ok(StepText {
        description: header.get("FILE_DESCRIPTION").context("no FILE_DESCRIPTION")?[0].texts()?,
        file: file[0].text()?,
        time: file[1].text()?,
        author: file[2].texts()?,
        organization: file[3].texts()?,
        system: file[5].text()?,
        assembly,
        bodies,
        placed: all("NEXT_ASSEMBLY_USAGE_OCCURRENCE").map(|placed| placed[1].text()).collect::<Result<_>>()?,
    })
}

/// The first colour anything in `value` leads to.
fn colour_under(records: &BTreeMap<u64, Record>, value: &Value) -> Option<[u8; 3]> {
    match value {
        Value::List(values) => values.iter().find_map(|value| colour_under(records, value)),
        Value::Entity(id) => match records.get(id)? {
            (keyword, values) if keyword == "COLOUR_RGB" => {
                let level = |at: usize| if let Value::Number(level) = values[at] { (level * 255.0).round() as u8 } else { 0 };
                Some([level(1), level(2), level(3)])
            }
            (_, values) => values.iter().find_map(|value| colour_under(records, value)),
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{decoded, read, StepBody};

    #[test]
    fn a_string_is_what_the_standard_says_it_is() {
        assert_eq!(decoded(r"\X2\041A043E0440\X0\ a\\b").unwrap(), r"Кор a\b");
        assert_eq!(decoded("\\X4\\0001F642\\X0\\").unwrap(), "🙂");
        assert_eq!(decoded("two \nlines").unwrap(), "two lines");
        assert!(decoded("Корпус").unwrap_err().to_string().contains("alphabet"));
        assert!(decoded(r"a\b").is_err());
        assert!(decoded(r"\X2\04\X0\").is_err());
    }

    #[test]
    fn a_file_is_read_to_its_names_and_colours() {
        let file = "ISO-10303-21;\nHEADER;\n/* it's (a note) */\nFILE_DESCRIPTION(('a','b'),'2;1');\n\
            FILE_NAME('it''s.step','now',(''),(''),'by','ParCAD 1','');\nFILE_SCHEMA(('X'));\nENDSEC;\nDATA;\n\
            #1 = SHAPE_DEFINITION_REPRESENTATION(#2,#6);\n#2 = PRODUCT_DEFINITION_SHAPE('','',#3);\n\
            #3 = PRODUCT_DEFINITION('design','',#4,$);\n#4 = PRODUCT_DEFINITION_FORMATION('','',#5);\n\
            #5 = PRODUCT('lid','lid','',());\n#6 = SHAPE_REPRESENTATION('',(#7,#8),#9);\n\
            #7 = AXIS2_PLACEMENT_3D('',$,$,$);\n#8 = MANIFOLD_SOLID_BREP('lid',$);\n\
            #9 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );\n\
            #10 = STYLED_ITEM('color',(#11),#8);\n#11 = COLOUR_RGB('',1.,0.5,-1.E-7);\nENDSEC;\nEND-ISO-10303-21;\n";
        let read = read(file).unwrap();
        assert_eq!(read.bodies, [StepBody { name: "lid".into(), colours: vec![Some([255, 128, 0])] }]);
        assert_eq!((read.file.as_str(), read.assembly), ("it's.step", None));
        assert_eq!(read.description, ["a", "b"]);
    }
}
