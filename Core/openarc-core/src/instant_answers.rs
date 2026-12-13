//! Instant answers in the command bar: what the typed text asks for before it is searched. Sums and unit
//! conversions are worked out here; currencies, weather, flights and encyclopedia entries are only recognized,
//! and the platform fetches their answer.

/// What the typed text asks the command bar to answer.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum CoreInstantAnswerQuery {
    /// A sum such as `12*(3+4)` and its value.
    Calculation { expression: String, value: f64 },
    /// `10 km in miles`: the amount in both units.
    Conversion { amount: f64, value: f64, from_unit: String, to_unit: String },
    /// `120 dollars in euros`: ISO 4217 codes; the platform fetches the rate.
    Currency { amount: f64, from_code: String, to_code: String },
    /// `weather`, `weather in Paris`: no place means where the person is.
    Weather { place: Option<String> },
    /// A flight number such as `BA185`, without the space.
    Flight { code: String },
    /// Words that may name an encyclopedia entry.
    Lookup { text: String },
}

#[uniffi::export(name = "core_instant_answer_query")]
pub fn instant_answer_query(text: String) -> Option<CoreInstantAnswerQuery> {
    query(&text)
}

/// While fetching another answer of the same kind, keep the card only as the user types more
/// of its query. Compare with the query that produced the card, not the last keystroke.
#[uniffi::export(name = "core_instant_answer_continues_query")]
pub fn continues_query(answered: String, current: String) -> bool {
    let answered = answered.trim();
    !answered.is_empty() && crate::sync::text::has_prefix(&current.trim().to_lowercase(), &answered.to_lowercase())
}

pub fn query(text: &str) -> Option<CoreInstantAnswerQuery> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 120 {
        return None;
    }
    if let Some(answer) = conversion(trimmed) {
        return Some(answer);
    }
    if let Some(answer) = calculation(trimmed) {
        return Some(answer);
    }
    if let Some(answer) = weather(trimmed) {
        return Some(answer);
    }
    if let Some(code) = flight(trimmed) {
        return Some(CoreInstantAnswerQuery::Flight { code });
    }
    lookup(trimmed).map(|text| CoreInstantAnswerQuery::Lookup { text })
}

// MARK: - Sums

fn calculation(text: &str) -> Option<CoreInstantAnswerQuery> {
    let expression = text.strip_suffix('=').unwrap_or(text).trim();
    let tokens = tokenize(expression)?;
    // A bare number, or a number with a sign, is no sum.
    let operations =
        tokens.iter().filter(|token| matches!(token, Token::Operator(_) | Token::Function(_) | Token::Percent)).count();
    let numbers = tokens.iter().filter(|token| matches!(token, Token::Number(_) | Token::Constant(_))).count();
    let constants = tokens.iter().filter(|token| matches!(token, Token::Constant(_))).count();
    // `pi` alone, and `2pi`, which multiplies.
    let implicit = constants > 0 && (numbers > 1 || matches!(expression.to_lowercase().as_str(), "pi" | "π"));
    if (operations == 0 && !implicit) || numbers == 0 {
        return None;
    }
    if numbers == 1 && !implicit && !tokens.iter().any(|token| matches!(token, Token::Function(_) | Token::Percent)) {
        return None;
    }
    let mut parser = Parser { tokens: &tokens, position: 0 };
    let value = parser.expression()?;
    if parser.position != tokens.len() || !value.is_finite() {
        return None;
    }
    Some(CoreInstantAnswerQuery::Calculation { expression: expression.to_owned(), value: clean(value) })
}

/// Rounds away the binary noise of decimal sums: 0.1 + 0.2 is 0.3.
fn clean(value: f64) -> f64 {
    if value == 0.0 {
        return 0.0;
    }
    let digits = 11 - value.abs().log10().floor() as i32;
    if !(-300..=300).contains(&digits) {
        return value;
    }
    let scale = 10f64.powi(digits);
    let rounded = (value * scale).round() / scale;
    if rounded.is_finite() { rounded } else { value }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Constant(f64),
    Operator(char),
    Function(&'static str),
    Percent,
    Open,
    Close,
}

fn tokenize(text: &str) -> Option<Vec<Token>> {
    let characters: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < characters.len() {
        let character = characters[index];
        if character.is_whitespace() {
            index += 1;
            continue;
        }
        if character.is_ascii_digit() || character == '.' {
            let start = index;
            while index < characters.len() && (characters[index].is_ascii_digit() || characters[index] == '.') {
                index += 1;
            }
            let number: String = characters[start..index].iter().collect();
            tokens.push(Token::Number(number.parse().ok()?));
            continue;
        }
        if character.is_alphabetic() || character == 'π' {
            let start = index;
            while index < characters.len() && (characters[index].is_alphabetic() || characters[index] == 'π') {
                index += 1;
            }
            let word: String = characters[start..index].iter().collect::<String>().to_lowercase();
            tokens.push(match word.as_str() {
                "pi" | "π" => Token::Constant(std::f64::consts::PI),
                "e" => Token::Constant(std::f64::consts::E),
                "sqrt" => Token::Function("sqrt"),
                "sin" => Token::Function("sin"),
                "cos" => Token::Function("cos"),
                "tan" => Token::Function("tan"),
                "ln" => Token::Function("ln"),
                "log" => Token::Function("log"),
                "abs" => Token::Function("abs"),
                // `12% of 340` is a share of a number.
                "x" | "of" => Token::Operator('*'),
                _ => return None,
            });
            continue;
        }
        let token = match character {
            '+' => Token::Operator('+'),
            '-' | '−' | '–' => Token::Operator('-'),
            '*' | '×' | '·' => {
                if characters.get(index + 1) == Some(&'*') {
                    index += 1;
                    Token::Operator('^')
                } else {
                    Token::Operator('*')
                }
            }
            '/' | '÷' => Token::Operator('/'),
            '^' => Token::Operator('^'),
            '%' => Token::Percent,
            '(' => Token::Open,
            ')' => Token::Close,
            '√' => Token::Function("sqrt"),
            _ => return None,
        };
        tokens.push(token);
        index += 1;
    }
    Some(tokens)
}

struct Parser<'a> {
    tokens: &'a [Token],
    position: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.position)
    }

    fn expression(&mut self) -> Option<f64> {
        let mut value = self.term()?;
        while let Some(Token::Operator(operator @ ('+' | '-'))) = self.peek().cloned() {
            self.position += 1;
            let start = self.position;
            let right = self.term()?;
            // `200 + 10%` adds a tenth of 200, as calculators do.
            let right = if matches!(self.tokens.get(self.position - 1), Some(Token::Percent))
                && self.tokens[start..self.position].iter().filter(|token| **token == Token::Percent).count() == 1
            {
                value * right
            } else {
                right
            };
            value = if operator == '+' { value + right } else { value - right };
        }
        Some(value)
    }

    fn term(&mut self) -> Option<f64> {
        let mut value = self.power()?;
        loop {
            match self.peek().cloned() {
                Some(Token::Operator(operator @ ('*' | '/'))) => {
                    self.position += 1;
                    let right = self.power()?;
                    value = if operator == '*' { value * right } else { value / right };
                }
                // `2(3+4)` and `2pi` multiply.
                Some(Token::Open | Token::Constant(_) | Token::Function(_)) => {
                    let right = self.power()?;
                    value *= right;
                }
                _ => return Some(value),
            }
        }
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if let Some(Token::Operator('^')) = self.peek() {
            self.position += 1;
            let exponent = self.power()?;
            return Some(base.powf(exponent));
        }
        Some(base)
    }

    fn unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(Token::Operator('-')) => {
                self.position += 1;
                Some(-self.unary()?)
            }
            Some(Token::Operator('+')) => {
                self.position += 1;
                self.unary()
            }
            _ => self.postfix(),
        }
    }

    fn postfix(&mut self) -> Option<f64> {
        let mut value = self.primary()?;
        while let Some(Token::Percent) = self.peek() {
            self.position += 1;
            value /= 100.0;
        }
        Some(value)
    }

    fn primary(&mut self) -> Option<f64> {
        let token = self.peek()?.clone();
        self.position += 1;
        match token {
            Token::Number(value) | Token::Constant(value) => Some(value),
            Token::Open => {
                let value = self.expression()?;
                match self.peek() {
                    Some(Token::Close) => {
                        self.position += 1;
                        Some(value)
                    }
                    // An open bracket at the end closes itself.
                    None => Some(value),
                    _ => None,
                }
            }
            Token::Function(name) => {
                let argument = self.power()?;
                Some(match name {
                    "sqrt" => argument.sqrt(),
                    "sin" => argument.sin(),
                    "cos" => argument.cos(),
                    "tan" => argument.tan(),
                    "ln" => argument.ln(),
                    "log" => argument.log10(),
                    "abs" => argument.abs(),
                    _ => return None,
                })
            }
            _ => None,
        }
    }
}

// MARK: - Units and currencies

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dimension {
    Length,
    Mass,
    Temperature,
    Volume,
    Speed,
    Area,
    Data,
    Time,
}

/// A unit: its dimension, its size in the dimension's base unit, its symbol, and the names it is typed as.
struct Unit {
    dimension: Dimension,
    factor: f64,
    symbol: &'static str,
    names: &'static [&'static str],
}

const UNITS: &[Unit] = &[
    Unit {
        dimension: Dimension::Length,
        factor: 0.001,
        symbol: "mm",
        names: &[
            "mm",
            "millimeter",
            "millimeters",
            "millimetre",
            "millimetres",
            "мм",
            "миллиметр",
            "миллиметров",
            "миллиметра",
        ],
    },
    Unit {
        dimension: Dimension::Length,
        factor: 0.01,
        symbol: "cm",
        names: &[
            "cm",
            "centimeter",
            "centimeters",
            "centimetre",
            "centimetres",
            "см",
            "сантиметр",
            "сантиметров",
            "сантиметра",
        ],
    },
    Unit {
        dimension: Dimension::Length,
        factor: 1.0,
        symbol: "m",
        names: &["m", "meter", "meters", "metre", "metres", "м", "метр", "метров", "метра"],
    },
    Unit {
        dimension: Dimension::Length,
        factor: 1000.0,
        symbol: "km",
        names: &[
            "km",
            "kilometer",
            "kilometers",
            "kilometre",
            "kilometres",
            "км",
            "километр",
            "километров",
            "километра",
        ],
    },
    Unit {
        dimension: Dimension::Length,
        factor: 0.0254,
        symbol: "in",
        names: &["in", "inch", "inches", "\"", "дюйм", "дюймов", "дюйма"],
    },
    Unit {
        dimension: Dimension::Length,
        factor: 0.3048,
        symbol: "ft",
        names: &["ft", "foot", "feet", "'", "фут", "футов", "фута"],
    },
    Unit {
        dimension: Dimension::Length,
        factor: 0.9144,
        symbol: "yd",
        names: &["yd", "yard", "yards", "ярд", "ярдов", "ярда"],
    },
    Unit {
        dimension: Dimension::Length,
        factor: 1609.344,
        symbol: "mi",
        names: &["mi", "mile", "miles", "миля", "миль", "мили"],
    },
    Unit {
        dimension: Dimension::Length,
        factor: 1852.0,
        symbol: "nmi",
        names: &["nmi", "nautical mile", "nautical miles"],
    },
    Unit {
        dimension: Dimension::Mass,
        factor: 0.000001,
        symbol: "mg",
        names: &["mg", "milligram", "milligrams", "мг"],
    },
    Unit {
        dimension: Dimension::Mass,
        factor: 0.001,
        symbol: "g",
        names: &["g", "gram", "grams", "gramme", "grammes", "г", "грамм", "граммов", "грамма"],
    },
    Unit {
        dimension: Dimension::Mass,
        factor: 1.0,
        symbol: "kg",
        names: &["kg", "kilo", "kilos", "kilogram", "kilograms", "кг", "килограмм", "килограммов", "килограмма"],
    },
    Unit {
        dimension: Dimension::Mass,
        factor: 1000.0,
        symbol: "t",
        names: &["t", "tonne", "tonnes", "metric ton", "metric tons", "т", "тонна", "тонн", "тонны"],
    },
    Unit {
        dimension: Dimension::Mass,
        factor: 0.028349523125,
        symbol: "oz",
        names: &["oz", "ounce", "ounces", "унция", "унций", "унции"],
    },
    Unit {
        dimension: Dimension::Mass,
        factor: 0.45359237,
        symbol: "lb",
        names: &["lb", "lbs", "pound", "pounds", "фунт", "фунтов", "фунта"],
    },
    Unit { dimension: Dimension::Mass, factor: 6.35029318, symbol: "st", names: &["st", "stone", "stones"] },
    Unit {
        dimension: Dimension::Temperature,
        factor: 0.0,
        symbol: "°C",
        names: &[
            "c",
            "°c",
            "celsius",
            "degrees celsius",
            "degree celsius",
            "℃",
            "цельсий",
            "цельсия",
            "градусов цельсия",
        ],
    },
    Unit {
        dimension: Dimension::Temperature,
        factor: 1.0,
        symbol: "°F",
        names: &[
            "f",
            "°f",
            "fahrenheit",
            "degrees fahrenheit",
            "degree fahrenheit",
            "℉",
            "фаренгейт",
            "фаренгейта",
            "градусов фаренгейта",
        ],
    },
    Unit {
        dimension: Dimension::Temperature,
        factor: 2.0,
        symbol: "K",
        names: &["k", "kelvin", "kelvins", "кельвин", "кельвинов"],
    },
    Unit {
        dimension: Dimension::Volume,
        factor: 0.001,
        symbol: "ml",
        names: &["ml", "milliliter", "milliliters", "millilitre", "millilitres", "мл", "миллилитр", "миллилитров"],
    },
    Unit {
        dimension: Dimension::Volume,
        factor: 1.0,
        symbol: "l",
        names: &["l", "liter", "liters", "litre", "litres", "л", "литр", "литров", "литра"],
    },
    Unit {
        dimension: Dimension::Volume,
        factor: 0.00492892159375,
        symbol: "tsp",
        names: &["tsp", "teaspoon", "teaspoons", "чайная ложка", "чайных ложек"],
    },
    Unit {
        dimension: Dimension::Volume,
        factor: 0.01478676478125,
        symbol: "tbsp",
        names: &["tbsp", "tablespoon", "tablespoons", "столовая ложка", "столовых ложек"],
    },
    Unit {
        dimension: Dimension::Volume,
        factor: 0.0295735295625,
        symbol: "fl oz",
        names: &["fl oz", "fluid ounce", "fluid ounces"],
    },
    Unit {
        dimension: Dimension::Volume,
        factor: 0.2365882365,
        symbol: "cup",
        names: &["cup", "cups", "чашка", "чашки", "чашек", "стакан", "стакана", "стаканов"],
    },
    Unit {
        dimension: Dimension::Volume,
        factor: 0.473176473,
        symbol: "pt",
        names: &["pt", "pint", "pints", "пинта", "пинт", "пинты"],
    },
    Unit {
        dimension: Dimension::Volume,
        factor: 0.946352946,
        symbol: "qt",
        names: &["qt", "quart", "quarts", "кварта", "кварт"],
    },
    Unit {
        dimension: Dimension::Volume,
        factor: 3.785411784,
        symbol: "gal",
        names: &["gal", "gallon", "gallons", "галлон", "галлонов", "галлона"],
    },
    Unit {
        dimension: Dimension::Speed,
        factor: 1.0,
        symbol: "m/s",
        names: &["m/s", "mps", "meters per second", "metres per second", "м/с"],
    },
    Unit {
        dimension: Dimension::Speed,
        factor: 1.0 / 3.6,
        symbol: "km/h",
        names: &["km/h", "kmh", "kph", "kmph", "kilometers per hour", "kilometres per hour", "км/ч"],
    },
    Unit {
        dimension: Dimension::Speed,
        factor: 0.44704,
        symbol: "mph",
        names: &["mph", "miles per hour", "mi/h", "миль в час"],
    },
    Unit {
        dimension: Dimension::Speed,
        factor: 0.514444444444,
        symbol: "kn",
        names: &["kn", "kt", "knot", "knots", "узел", "узлов", "узла"],
    },
    Unit {
        dimension: Dimension::Area,
        factor: 1.0,
        symbol: "m²",
        names: &[
            "m2",
            "m²",
            "sq m",
            "square meter",
            "square meters",
            "square metre",
            "square metres",
            "м2",
            "м²",
            "кв м",
            "квадратных метров",
        ],
    },
    Unit {
        dimension: Dimension::Area,
        factor: 1_000_000.0,
        symbol: "km²",
        names: &[
            "km2",
            "km²",
            "sq km",
            "square kilometer",
            "square kilometers",
            "square kilometre",
            "square kilometres",
            "км2",
            "км²",
        ],
    },
    Unit {
        dimension: Dimension::Area,
        factor: 0.09290304,
        symbol: "ft²",
        names: &["ft2", "ft²", "sq ft", "square foot", "square feet"],
    },
    Unit {
        dimension: Dimension::Area,
        factor: 4046.8564224,
        symbol: "ac",
        names: &["ac", "acre", "acres", "акр", "акров", "акра"],
    },
    Unit {
        dimension: Dimension::Area,
        factor: 10_000.0,
        symbol: "ha",
        names: &["ha", "hectare", "hectares", "га", "гектар", "гектаров", "гектара"],
    },
    Unit {
        dimension: Dimension::Data,
        factor: 1.0,
        symbol: "B",
        names: &["b", "byte", "bytes", "байт", "байта", "байтов"],
    },
    Unit {
        dimension: Dimension::Data,
        factor: 1e3,
        symbol: "KB",
        names: &["kb", "kilobyte", "kilobytes", "кб", "килобайт", "килобайта"],
    },
    Unit {
        dimension: Dimension::Data,
        factor: 1e6,
        symbol: "MB",
        names: &["mb", "megabyte", "megabytes", "мб", "мегабайт", "мегабайта"],
    },
    Unit {
        dimension: Dimension::Data,
        factor: 1e9,
        symbol: "GB",
        names: &["gb", "gigabyte", "gigabytes", "гб", "гигабайт", "гигабайта"],
    },
    Unit {
        dimension: Dimension::Data,
        factor: 1e12,
        symbol: "TB",
        names: &["tb", "terabyte", "terabytes", "тб", "терабайт", "терабайта"],
    },
    Unit { dimension: Dimension::Data, factor: 1024.0, symbol: "KiB", names: &["kib", "kibibyte", "kibibytes"] },
    Unit { dimension: Dimension::Data, factor: 1_048_576.0, symbol: "MiB", names: &["mib", "mebibyte", "mebibytes"] },
    Unit {
        dimension: Dimension::Data,
        factor: 1_073_741_824.0,
        symbol: "GiB",
        names: &["gib", "gibibyte", "gibibytes"],
    },
    Unit {
        dimension: Dimension::Time,
        factor: 1.0,
        symbol: "s",
        names: &["s", "sec", "secs", "second", "seconds", "с", "сек", "секунда", "секунд", "секунды"],
    },
    Unit {
        dimension: Dimension::Time,
        factor: 60.0,
        symbol: "min",
        names: &["min", "mins", "minute", "minutes", "мин", "минута", "минут", "минуты"],
    },
    Unit {
        dimension: Dimension::Time,
        factor: 3600.0,
        symbol: "h",
        names: &["h", "hr", "hrs", "hour", "hours", "ч", "час", "часа", "часов"],
    },
    Unit {
        dimension: Dimension::Time,
        factor: 86400.0,
        symbol: "d",
        names: &["d", "day", "days", "день", "дня", "дней", "сутки", "суток"],
    },
    Unit {
        dimension: Dimension::Time,
        factor: 604_800.0,
        symbol: "wk",
        names: &["wk", "week", "weeks", "неделя", "недели", "недель"],
    },
];

/// ISO 4217 codes and the names and signs they are typed as.
const CURRENCIES: &[(&str, &[&str])] = &[
    (
        "USD",
        &[
            "usd",
            "$",
            "us$",
            "dollar",
            "dollars",
            "us dollar",
            "us dollars",
            "buck",
            "bucks",
            "доллар",
            "долларов",
            "доллара",
            "доллары",
            "долларах",
            "бакс",
            "баксов",
        ],
    ),
    ("EUR", &["eur", "€", "euro", "euros", "евро"]),
    (
        "GBP",
        &[
            "gbp",
            "£",
            "pound sterling",
            "pounds sterling",
            "british pound",
            "british pounds",
            "фунт стерлингов",
            "фунтов стерлингов",
        ],
    ),
    ("JPY", &["jpy", "¥", "yen", "japanese yen", "иена", "иен", "иены", "йена", "йен"]),
    ("CNY", &["cny", "rmb", "yuan", "renminbi", "юань", "юаней", "юаня"]),
    (
        "RUB",
        &[
            "rub",
            "₽",
            "ruble",
            "rubles",
            "rouble",
            "roubles",
            "рубль",
            "рублей",
            "рубля",
            "рубли",
            "рублях",
            "руб",
            "р",
        ],
    ),
    ("UAH", &["uah", "₴", "hryvnia", "hryvnias", "гривна", "гривен", "гривны"]),
    ("KZT", &["kzt", "₸", "tenge", "тенге"]),
    ("GEL", &["gel", "₾", "lari", "лари"]),
    ("AMD", &["amd", "֏", "dram", "драм", "драмов"]),
    ("TRY", &["try", "₺", "lira", "turkish lira", "лира", "лир", "лиры"]),
    ("CHF", &["chf", "swiss franc", "swiss francs", "франк", "франков", "франка"]),
    ("CAD", &["cad", "c$", "canadian dollar", "canadian dollars"]),
    ("AUD", &["aud", "a$", "australian dollar", "australian dollars"]),
    ("INR", &["inr", "₹", "rupee", "rupees", "indian rupee", "рупия", "рупий"]),
    ("KRW", &["krw", "₩", "won", "korean won", "вона", "вон"]),
    ("PLN", &["pln", "zł", "zloty", "zlotys", "злотый", "злотых"]),
    ("SEK", &["sek", "swedish krona", "swedish kronor"]),
    ("NOK", &["nok", "norwegian krone", "norwegian kroner"]),
    ("DKK", &["dkk", "danish krone", "danish kroner"]),
    ("CZK", &["czk", "koruna", "czech koruna", "крона", "крон"]),
    ("HKD", &["hkd", "hk$", "hong kong dollar", "hong kong dollars"]),
    ("SGD", &["sgd", "s$", "singapore dollar", "singapore dollars"]),
    ("BRL", &["brl", "r$", "real", "reais", "brazilian real"]),
    ("MXN", &["mxn", "mex$", "mexican peso", "mexican pesos", "peso", "pesos", "песо"]),
    ("AED", &["aed", "dirham", "dirhams", "дирхам", "дирхамов"]),
    ("ILS", &["ils", "₪", "shekel", "shekels", "шекель", "шекелей"]),
    ("THB", &["thb", "฿", "baht", "бат", "батов"]),
    ("BTC", &["btc", "₿", "bitcoin", "bitcoins", "биткоин", "биткоинов"]),
];

const CONNECTORS: &[&str] = &[" in ", " to ", " into ", " as ", " в ", " во ", " = ", " -> ", " → ", " to"];

fn conversion(text: &str) -> Option<CoreInstantAnswerQuery> {
    let lowered = text.to_lowercase();
    let lowered = lowered.trim_start_matches("convert ").trim_start_matches("сколько ").trim();
    let (left, right) = CONNECTORS.iter().find_map(|connector| {
        let index = lowered.rfind(connector)?;
        Some((lowered[..index].trim(), lowered[index + connector.len()..].trim()))
    })?;
    if left.is_empty() || right.is_empty() {
        return None;
    }
    let (amount, from) = amount_and_name(left)?;
    let to = right.trim_end_matches('?').trim();
    if let (Some(from_code), Some(to_code)) = (currency_code(&from), currency_code(to)) {
        if from_code == to_code {
            return None;
        }
        return Some(CoreInstantAnswerQuery::Currency {
            amount,
            from_code: from_code.to_owned(),
            to_code: to_code.to_owned(),
        });
    }
    let from_unit = unit(&from)?;
    let to_unit = unit(to)?;
    if from_unit.dimension != to_unit.dimension || std::ptr::eq(from_unit, to_unit) {
        return None;
    }
    let value = if from_unit.dimension == Dimension::Temperature {
        from_kelvin(to_kelvin(amount, from_unit.factor), to_unit.factor)
    } else {
        amount * from_unit.factor / to_unit.factor
    };
    if !value.is_finite() {
        return None;
    }
    Some(CoreInstantAnswerQuery::Conversion {
        amount,
        value: clean(value),
        from_unit: from_unit.symbol.to_owned(),
        to_unit: to_unit.symbol.to_owned(),
    })
}

/// Celsius is 0, Fahrenheit 1, Kelvin 2.
fn to_kelvin(value: f64, scale: f64) -> f64 {
    match scale as i32 {
        0 => value + 273.15,
        1 => (value - 32.0) * 5.0 / 9.0 + 273.15,
        _ => value,
    }
}

fn from_kelvin(value: f64, scale: f64) -> f64 {
    match scale as i32 {
        0 => value - 273.15,
        1 => (value - 273.15) * 9.0 / 5.0 + 32.0,
        _ => value,
    }
}

/// `120 dollars`, `$120`, `120$`, `1.5k usd`: the amount and the name beside it.
fn amount_and_name(text: &str) -> Option<(f64, String)> {
    let text = text.trim();
    let start = text.find(|character: char| character.is_ascii_digit() || character == '.')?;
    let end = text[start..]
        .find(|character: char| !(character.is_ascii_digit() || character == '.' || character == ','))
        .map_or(text.len(), |offset| start + offset);
    let number = text[start..end].replace(',', "");
    let mut amount: f64 = number.parse().ok()?;
    let mut rest = text[end..].trim();
    let before = text[..start].trim();
    for (suffix, multiplier) in [("k ", 1e3), ("m ", 1e6)] {
        if let Some(stripped) = rest.strip_prefix(suffix) {
            amount *= multiplier;
            rest = stripped.trim();
        }
    }
    let name = match (before.is_empty(), rest.is_empty()) {
        (true, false) => rest,
        (false, true) => before,
        _ => return None,
    };
    Some((amount, name.to_owned()))
}

fn unit(name: &str) -> Option<&'static Unit> {
    let name = name.trim().trim_start_matches("degrees ").trim_start_matches("degree ").trim();
    let name = if name == "degrees" { return None } else { name };
    UNITS.iter().find(|unit| unit.names.contains(&name)).or_else(|| {
        let with_degrees = format!("degrees {name}");
        UNITS.iter().find(|unit| unit.names.contains(&with_degrees.as_str()))
    })
}

fn currency_code(name: &str) -> Option<&'static str> {
    let name = name.trim();
    CURRENCIES.iter().find(|(_, names)| names.contains(&name)).map(|(code, _)| *code).or_else(|| {
        let upper = name.to_uppercase();
        CURRENCIES.iter().find(|(code, _)| *code == upper).map(|(code, _)| *code)
    })
}

// MARK: - Weather, flights, lookups

const WEATHER_WORDS: &[&str] = &["weather", "forecast", "погода", "прогноз погоды", "прогноз"];

fn weather(text: &str) -> Option<CoreInstantAnswerQuery> {
    let lowered = text.to_lowercase();
    let lowered = lowered.trim_end_matches('?').trim();
    for word in WEATHER_WORDS {
        if lowered == *word || lowered == format!("{word} today") || lowered == format!("{word} сегодня") {
            return Some(CoreInstantAnswerQuery::Weather { place: None });
        }
        for prefix in [format!("{word} in "), format!("{word} for "), format!("{word} в "), format!("{word} во ")] {
            if let Some(place) = lowered.strip_prefix(prefix.as_str()) {
                return place_name(text, place).map(|place| CoreInstantAnswerQuery::Weather { place: Some(place) });
            }
        }
        if let Some(place) = lowered.strip_suffix(format!(" {word}").as_str()) {
            return place_name(text, place).map(|place| CoreInstantAnswerQuery::Weather { place: Some(place) });
        }
    }
    None
}

/// The place as typed, keeping its capitals.
fn place_name(original: &str, lowered_place: &str) -> Option<String> {
    let place = lowered_place.trim();
    if place.is_empty() || place.chars().count() > 60 || place.chars().any(|character| character.is_ascii_digit()) {
        return None;
    }
    let lowered_original = original.to_lowercase();
    let start = lowered_original.find(place)?;
    original.get(start..start + place.len()).map(|slice| slice.trim().to_owned())
}

/// `BA185`, `ba 185`, `flight LH400`, `BAW185`, `U2 1234`: a two-character airline code with a letter, or a
/// three-letter one, then one to four digits.
fn flight(text: &str) -> Option<String> {
    let lowered = text.to_lowercase();
    let text = lowered.trim().trim_start_matches("flight ").trim_start_matches("рейс ").trim();
    let parts: Vec<&str> = text.split_whitespace().collect();
    let candidates: Vec<(String, String)> = match parts.as_slice() {
        [airline, number] => vec![((*airline).to_owned(), (*number).to_owned())],
        [code] => [2, 3]
            .iter()
            .filter(|length| code.len() > **length && code.is_char_boundary(**length))
            .map(|length| (code[..*length].to_owned(), code[*length..].to_owned()))
            .collect(),
        _ => return None,
    };
    candidates.into_iter().find_map(|(airline, number)| {
        let airline_ok = match airline.len() {
            2 => {
                airline.chars().all(|character| character.is_ascii_alphanumeric())
                    && airline.chars().any(|character| character.is_ascii_alphabetic())
            }
            3 => airline.chars().all(|character| character.is_ascii_alphabetic()),
            _ => false,
        };
        let number_ok = (1..=4).contains(&number.len())
            && number.chars().all(|character| character.is_ascii_digit())
            && !number.trim_start_matches('0').is_empty();
        (airline_ok && number_ok).then(|| format!("{}{}", airline.to_uppercase(), number))
    })
}

/// One to six words of letters: perhaps the name of a person, a place or a thing.
fn lookup(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() || words.len() > 6 || text.chars().count() < 3 {
        return None;
    }
    let allowed = |character: char| character.is_alphabetic() || matches!(character, '-' | '\'' | '’' | '.' | ',');
    if !text.chars().all(|character| character.is_whitespace() || allowed(character)) {
        return None;
    }
    // An address: `apple.com`.
    if words.len() == 1 && text.contains('.') {
        return None;
    }
    Some(words.join(" "))
}

// MARK: - Answers from services

// What a platform without the Mac app's Swift (the desktop shell) needs to answer the queries the services answer:
// the addresses to ask, and what to read from their JSON. Numbers and currencies are formatted by the platform, in
// the person's locale.

/// `12*(3+4)` as `12 × (3 + 4)`, as the answer shows what it worked out.
pub fn display_expression(expression: &str) -> String {
    let mut result = String::new();
    for character in expression.chars().filter(|character| !character.is_whitespace()) {
        match character {
            '·' | '*' | '×' => result.push_str(" × "),
            '/' | '÷' => result.push_str(" ÷ "),
            '+' => result.push_str(" + "),
            '-' | '–' | '−' => {
                // A sign stays with its number.
                let after_operand =
                    result.chars().last().is_some_and(|last| last.is_numeric() || last == ')' || last == '%');
                result.push_str(if after_operand { " − " } else { "−" });
            }
            other => result.push(other),
        }
    }
    result.replace("  ", " ").trim().to_owned()
}

/// A number as the person's locale writes it, with `grouping` between thousands and `decimal` before the
/// fraction, at most `maximum_fraction_digits` of it; very large and very small numbers in scientific notation, as
/// `NumberFormatter` writes them (`1.5E20`).
pub fn format_number(value: f64, maximum_fraction_digits: usize, grouping: &str, decimal: &str) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    if value.abs() >= 1e15 || (value.abs() < 1e-6 && value != 0.0) {
        let formatted = format!("{value:.9E}");
        let (mantissa, exponent) = formatted.split_once('E').unwrap_or((&formatted, "0"));
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.').replace('.', decimal);
        return format!("{mantissa}E{exponent}");
    }
    let rounded = format!("{:.*}", maximum_fraction_digits, value.abs());
    let (whole, fraction) = rounded.split_once('.').unwrap_or((&rounded, ""));
    let fraction = fraction.trim_end_matches('0');
    let digits: Vec<char> = whole.chars().collect();
    let mut grouped = String::new();
    for (index, digit) in digits.iter().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push_str(grouping);
        }
        grouped.push(*digit);
    }
    let negative = value < 0.0 && (grouped.chars().any(|digit| digit != '0') || !fraction.is_empty());
    let sign = if negative { "-" } else { "" };
    if fraction.is_empty() { format!("{sign}{grouped}") } else { format!("{sign}{grouped}{decimal}{fraction}") }
}

/// A query value as the services take it: letters, digits and `-._~` as they are, everything else escaped.
pub fn query_component(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn json(body: &[u8]) -> Option<serde_json::Value> {
    serde_json::from_slice(body).ok()
}

/// The latest rates against `from` (open.er-api.com, no account).
pub fn currency_url(from: &str) -> String {
    format!("https://open.er-api.com/v6/latest/{from}")
}

/// The rate from the currency the rates were asked for to `to`.
pub fn currency_rate(body: &[u8], to: &str) -> Option<f64> {
    let object = json(body)?;
    if object.get("result")?.as_str()? != "success" {
        return None;
    }
    object.get("rates")?.get(to)?.as_f64()
}

/// Open-Meteo's geocoding for a place's name, in `language`.
pub fn geocoding_url(place: &str, language: &str) -> String {
    format!(
        "https://geocoding-api.open-meteo.com/v1/search?count=1&language={}&name={}",
        query_component(language),
        query_component(place)
    )
}

/// The first place found: its latitude, longitude and name.
pub fn geocoded_place(body: &[u8]) -> Option<(f64, f64, Option<String>)> {
    let object = json(body)?;
    let first = object.get("results")?.as_array()?.first()?;
    Some((
        first.get("latitude")?.as_f64()?,
        first.get("longitude")?.as_f64()?,
        first.get("name").and_then(|name| name.as_str()).map(str::to_owned),
    ))
}

/// Today's forecast at a place, in Fahrenheit when the person's locale uses it.
pub fn forecast_url(latitude: f64, longitude: f64, fahrenheit: bool) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={latitude}&longitude={longitude}\
         &current=temperature_2m,weather_code,is_day&daily=temperature_2m_max,temperature_2m_min\
         &timezone=auto&forecast_days=1{}",
        if fahrenheit { "&temperature_unit=fahrenheit" } else { "" }
    )
}

/// The weather now and today's range.
#[derive(Clone, Debug, PartialEq)]
pub struct Forecast {
    pub temperature: f64,
    pub condition: WeatherCondition,
    pub high: Option<f64>,
    pub low: Option<f64>,
}

pub fn forecast(body: &[u8]) -> Option<Forecast> {
    let object = json(body)?;
    let current = object.get("current")?;
    let temperature = current.get("temperature_2m")?.as_f64()?;
    let code = current.get("weather_code")?.as_i64()?;
    let is_day = current.get("is_day").and_then(|value| value.as_i64()).unwrap_or(1) == 1;
    let first = |key: &str| object.get("daily")?.get(key)?.as_array()?.first()?.as_f64();
    Some(Forecast {
        temperature,
        condition: WeatherCondition::new(code, is_day),
        high: first("temperature_2m_max"),
        low: first("temperature_2m_min"),
    })
}

/// A WMO weather code as words and an SF Symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeatherCondition {
    pub title: &'static str,
    pub symbol: &'static str,
}

impl WeatherCondition {
    pub fn new(code: i64, is_day: bool) -> Self {
        let (title, symbol) = match code {
            0 => ("Clear", if is_day { "sun.max.fill" } else { "moon.stars.fill" }),
            1 | 2 => ("Partly Cloudy", if is_day { "cloud.sun.fill" } else { "cloud.moon.fill" }),
            45 | 48 => ("Fog", "cloud.fog.fill"),
            51..=57 => ("Drizzle", "cloud.drizzle.fill"),
            61..=67 | 80..=82 => ("Rain", "cloud.rain.fill"),
            71..=77 | 85 | 86 => ("Snow", "cloud.snow.fill"),
            95..=99 => ("Thunderstorm", "cloud.bolt.rain.fill"),
            _ => ("Cloudy", "cloud.fill"),
        };
        Self { title, symbol }
    }
}

/// A flight's route by its code (adsbdb, no account).
pub fn flight_url(code: &str) -> String {
    format!("https://api.adsbdb.com/v0/callsign/{}", query_component(code))
}

/// A flight's route, as its answer shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct FlightRoute {
    /// "BA185 · British Airways".
    pub title: String,
    /// "London (LHR) → Newark (EWR)".
    pub subtitle: String,
    /// The live map of the flight.
    pub page: String,
}

pub fn flight_route(body: &[u8], code: &str) -> Option<FlightRoute> {
    let object = json(body)?;
    let route = object.get("response")?.get("flightroute")?;
    let text = |value: &serde_json::Value, key: &str| value.get(key).and_then(|text| text.as_str()).map(str::to_owned);
    let place = |airport: &serde_json::Value| {
        let city = text(airport, "municipality").or_else(|| text(airport, "name")).unwrap_or_default();
        let code = text(airport, "iata_code").or_else(|| text(airport, "icao_code")).unwrap_or_default();
        if code.is_empty() { city } else { format!("{city} ({code})") }
    };
    let origin = place(route.get("origin")?);
    let destination = place(route.get("destination")?);
    let airline = route.get("airline").and_then(|airline| text(airline, "name"));
    let callsign = text(route, "callsign_iata").unwrap_or_else(|| code.to_owned());
    let icao = text(route, "callsign_icao").unwrap_or_else(|| code.to_owned());
    Some(FlightRoute {
        title: [Some(callsign), airline].into_iter().flatten().collect::<Vec<_>>().join(" · "),
        subtitle: format!("{origin} → {destination}"),
        page: format!("https://www.flightaware.com/live/flight/{icao}"),
    })
}

/// The encyclopedia the text is looked up in: Russian for Cyrillic, else English.
pub fn encyclopedia_host(text: &str) -> String {
    let cyrillic = text.chars().any(|character| ('\u{0400}'..='\u{04FF}').contains(&character));
    format!("https://{}.wikipedia.org", if cyrillic { "ru" } else { "en" })
}

/// The entry title search for the typed text.
pub fn encyclopedia_search_url(text: &str) -> String {
    format!(
        "{}/w/api.php?action=opensearch&limit=1&namespace=0&format=json&search={}",
        encyclopedia_host(text),
        query_component(text)
    )
}

/// The entry found, when its title is the typed text, ignoring case and accents.
pub fn encyclopedia_title(body: &[u8], text: &str) -> Option<String> {
    let list = json(body)?;
    let title = list.as_array()?.get(1)?.as_array()?.first()?.as_str()?.to_owned();
    (without_accents(&title) == without_accents(text)).then_some(title)
}

fn without_accents(text: &str) -> String {
    use icu_normalizer::DecomposingNormalizerBorrowed;
    use icu_properties::{CodePointMapData, props::GeneralCategory};
    let categories = CodePointMapData::<GeneralCategory>::new();
    DecomposingNormalizerBorrowed::new_nfd()
        .normalize(&crate::mobile_search::folded(text))
        .chars()
        .filter(|character| {
            !matches!(categories.get(*character), GeneralCategory::NonspacingMark | GeneralCategory::EnclosingMark)
        })
        .collect()
}

/// The summary of the entry `title` names.
pub fn encyclopedia_summary_url(text: &str, title: &str) -> String {
    format!("{}/api/rest_v1/page/summary/{}", encyclopedia_host(text), query_component(&title.replace(' ', "_")))
}

/// An encyclopedia entry, as its answer shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct EncyclopediaEntry {
    pub title: String,
    /// Its short description, or the start of its text, capitalized.
    pub subtitle: String,
    pub picture: Option<String>,
    pub page: String,
}

pub fn encyclopedia_entry(body: &[u8], text: &str, title: &str) -> Option<EncyclopediaEntry> {
    let summary = json(body)?;
    if summary.get("type")?.as_str()? != "standard" {
        return None;
    }
    let field = |key: &str| summary.get(key).and_then(|value| value.as_str()).map(str::to_owned);
    let description =
        field("description").or_else(|| field("extract").map(|extract| extract.chars().take(140).collect()))?;
    let mut characters = description.chars();
    let first = characters.next()?;
    let subtitle = first.to_uppercase().chain(characters).collect();
    let picture = summary.get("thumbnail").and_then(|thumbnail| thumbnail.get("source")?.as_str()).map(str::to_owned);
    let page = summary
        .get("content_urls")
        .and_then(|urls| urls.get("desktop")?.get("page")?.as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{}/wiki/{}", encyclopedia_host(text), title.replace(' ', "_")));
    Some(EncyclopediaEntry { title: field("title").unwrap_or_else(|| title.to_owned()), subtitle, picture, page })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str) -> Option<f64> {
        match query(text)? {
            CoreInstantAnswerQuery::Calculation { value, .. } | CoreInstantAnswerQuery::Conversion { value, .. } => {
                Some(value)
            }
            _ => None,
        }
    }

    #[test]
    fn an_answer_does_not_follow_a_replacement_or_a_shorter_query() {
        let keep = |answered: &str, current: &str| continues_query(answered.into(), current.into());
        assert!(!keep("SPAC", "Scout"));
        assert!(!keep("weather in Paris", "weather in Rome"));
        assert!(!keep("weather in Paris", "weather in Par"));
        assert!(!keep("   ", "Scout"));
        assert!(!keep("Scout", ""));
        assert!(keep("Scout", "  SCOUT "));
        assert!(keep("weather in Par", "Weather in Paris"));
        assert!(keep("Café", "CAFE\u{301} de Paris"));
    }

    #[test]
    fn works_out_sums() {
        assert_eq!(value("2+2"), Some(4.0));
        assert_eq!(value("12*(3+4)"), Some(84.0));
        assert_eq!(value("0.1+0.2"), Some(0.3));
        assert_eq!(value("2^10"), Some(1024.0));
        assert_eq!(value("2**3"), Some(8.0));
        assert_eq!(value("sqrt 16"), Some(4.0));
        assert_eq!(value("√9"), Some(3.0));
        assert_eq!(value("200+10%"), Some(220.0));
        assert_eq!(value("50%"), Some(0.5));
        assert_eq!(value("15% * 80"), Some(12.0));
        assert_eq!(value("12% of 340"), Some(40.8));
        let tau_at_twelve_digits = (std::f64::consts::TAU * 1e11).round() / 1e11;
        assert_eq!(value("2pi"), Some(tau_at_twelve_digits));
        assert_eq!(value("3 × 4 ÷ 2"), Some(6.0));
        assert_eq!(value("-3 + 5 ="), Some(2.0));
        assert_eq!(value("(1+2"), Some(3.0));
        assert_eq!(value("10/4"), Some(2.5));
    }

    #[test]
    fn leaves_numbers_and_words_alone() {
        assert!(value("42").is_none());
        assert!(value("-42").is_none());
        assert!(value("1/0").is_none());
        assert!(value("ipad 2").is_none());
        assert!(value("2+").is_none());
    }

    #[test]
    fn converts_units() {
        assert_eq!(value("10 km in miles"), Some(6.21371192237));
        assert_eq!(value("100 f to c"), Some(37.7777777778));
        assert_eq!(value("0 c in f"), Some(32.0));
        assert_eq!(value("5 ft to cm"), Some(152.4));
        assert_eq!(value("2 lb to kg"), Some(0.90718474));
        assert_eq!(value("1 gb in mb"), Some(1000.0));
        assert_eq!(value("60 mph to km/h"), Some(96.56064));
        assert_eq!(value("3 часа в минуты"), Some(180.0));
        assert!(value("10 km in kg").is_none());
        assert!(value("10 km in km").is_none());
    }

    #[test]
    fn recognizes_currencies() {
        assert_eq!(
            query("120 dollars in euros"),
            Some(CoreInstantAnswerQuery::Currency { amount: 120.0, from_code: "USD".into(), to_code: "EUR".into() })
        );
        assert_eq!(
            query("$1,500 to rub"),
            Some(CoreInstantAnswerQuery::Currency { amount: 1500.0, from_code: "USD".into(), to_code: "RUB".into() })
        );
        assert_eq!(
            query("100 евро в рублях"),
            Some(CoreInstantAnswerQuery::Currency { amount: 100.0, from_code: "EUR".into(), to_code: "RUB".into() })
        );
        assert_eq!(
            query("100 eur в rub"),
            Some(CoreInstantAnswerQuery::Currency { amount: 100.0, from_code: "EUR".into(), to_code: "RUB".into() })
        );
    }

    #[test]
    fn recognizes_weather() {
        assert_eq!(query("weather"), Some(CoreInstantAnswerQuery::Weather { place: None }));
        assert_eq!(query("Weather in Paris"), Some(CoreInstantAnswerQuery::Weather { place: Some("Paris".into()) }));
        assert_eq!(query("London weather"), Some(CoreInstantAnswerQuery::Weather { place: Some("London".into()) }));
        assert_eq!(query("погода в Москве"), Some(CoreInstantAnswerQuery::Weather { place: Some("Москве".into()) }));
    }

    #[test]
    fn recognizes_flights() {
        assert_eq!(query("BA185"), Some(CoreInstantAnswerQuery::Flight { code: "BA185".into() }));
        assert_eq!(query("ba 185"), Some(CoreInstantAnswerQuery::Flight { code: "BA185".into() }));
        assert_eq!(query("flight lh400"), Some(CoreInstantAnswerQuery::Flight { code: "LH400".into() }));
        assert_eq!(query("U2 1234"), Some(CoreInstantAnswerQuery::Flight { code: "U21234".into() }));
        assert_eq!(query("BAW185"), Some(CoreInstantAnswerQuery::Flight { code: "BAW185".into() }));
        assert_ne!(query("ipad 2"), Some(CoreInstantAnswerQuery::Flight { code: "IPAD2".into() }));
        assert_eq!(flight("12345"), None);
        assert_eq!(flight("a1"), None);
    }

    #[test]
    fn looks_up_names() {
        assert_eq!(query("brad pitt"), Some(CoreInstantAnswerQuery::Lookup { text: "brad pitt".into() }));
        assert_eq!(query("apple.com"), None);
        assert_eq!(query("how do i make the best pancakes ever at home"), None);
    }

    #[test]
    fn shows_sums_and_numbers_as_written() {
        assert_eq!(display_expression("12*(3+4)"), "12 × (3 + 4)");
        assert_eq!(display_expression("-3+5"), "−3 + 5");
        assert_eq!(display_expression("10/4-1"), "10 ÷ 4 − 1");
        assert_eq!(format_number(84.0, 10, ",", "."), "84");
        assert_eq!(format_number(1234567.25, 10, ",", "."), "1,234,567.25");
        assert_eq!(format_number(6.21371192237, 6, ",", "."), "6.213712");
        assert_eq!(format_number(-0.5, 2, " ", ","), "-0,5");
        assert_eq!(format_number(1.5e20, 10, ",", "."), "1.5E20");
    }

    #[test]
    fn reads_the_services() {
        assert_eq!(currency_rate(br#"{"result":"success","rates":{"EUR":0.9}}"#, "EUR"), Some(0.9));
        assert_eq!(currency_rate(br#"{"result":"error"}"#, "EUR"), None);
        let weather = forecast(
            br#"{"current":{"temperature_2m":12.4,"weather_code":2,"is_day":1},"daily":{"temperature_2m_max":[14.2],"temperature_2m_min":[6.1]}}"#,
        )
        .unwrap();
        assert_eq!(weather.condition, WeatherCondition { title: "Partly Cloudy", symbol: "cloud.sun.fill" });
        assert_eq!((weather.high, weather.low), (Some(14.2), Some(6.1)));
        let route = flight_route(
            br#"{"response":{"flightroute":{"callsign_iata":"BA185","callsign_icao":"BAW185","airline":{"name":"British Airways"},"origin":{"municipality":"London","iata_code":"LHR"},"destination":{"municipality":"Newark","iata_code":"EWR"}}}}"#,
            "BA185",
        )
        .unwrap();
        assert_eq!(route.title, "BA185 · British Airways");
        assert_eq!(route.subtitle, "London (LHR) → Newark (EWR)");
        assert_eq!(encyclopedia_title(r#"["cafe",["Café"]]"#.as_bytes(), "cafe"), Some("Café".into()));
        assert_eq!(encyclopedia_title(br#"["brad",["Bradford"]]"#, "brad"), None);
        assert_eq!(encyclopedia_host("Москва"), "https://ru.wikipedia.org");
        let entry = encyclopedia_entry(
            br#"{"type":"standard","title":"Brad Pitt","description":"american actor","thumbnail":{"source":"https://x/p.jpg"}}"#,
            "brad pitt",
            "Brad Pitt",
        )
        .unwrap();
        assert_eq!(entry.subtitle, "American actor");
        assert_eq!(entry.page, "https://en.wikipedia.org/wiki/Brad_Pitt");
    }
}
