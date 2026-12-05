// BrowserInstantAnswers.swift

import Foundation

// MARK: - BrowserInstantAnswer

/// What the command bar answers above its list while the text is typed: a
/// sum, a conversion, an exchange rate, the weather, a flight's route or an
/// encyclopedia entry.
struct BrowserInstantAnswer: Equatable {
    enum Kind: String, Equatable {
        case calculation
        case conversion
        case currency
        case weather
        case flight
        case encyclopedia
    }

    let kind: Kind
    /// The answer itself, as "84" or "12° Partly Cloudy".
    let title: String
    /// What it answers, as "12 × (3 + 4)" or "Moscow · H 14° L 6°".
    let subtitle: String
    /// Where a fetched answer comes from.
    var source: String?
    let symbolName: String
    /// A picture of the subject, as an encyclopedia entry's.
    var imageURL: URL?
    /// The page a click opens; nil searches the typed text.
    var openURL: URL?
    /// What a click copies in place of opening a page.
    var copyText: String?
}

// MARK: - BrowserInstantAnswerProviding

protocol BrowserInstantAnswerProviding: Sendable {
    /// The answer worked out without the network, if the text asks for one.
    func localAnswer(for query: String) -> BrowserInstantAnswer?
    /// The kind of answer `answer(for:)` would ask a service for, or nil.
    func networkAnswerKind(for query: String) -> BrowserInstantAnswer.Kind?
    func answer(for query: String) async -> BrowserInstantAnswer?
}

// MARK: - BrowserInstantAnswerService

/// Sums and conversions come from the Rust core (`instant_answers`); rates,
/// weather, flights and encyclopedia entries from free public services
/// without accounts, asked only with the text the person typed.
struct BrowserInstantAnswerService: BrowserInstantAnswerProviding {
    // MARK: Internal

    static let shared = BrowserInstantAnswerService()

    // MARK: Private

    private let session: URLSession
    private let locale: Locale

    init(session: URLSession = BrowserInstantAnswerService.makeSession(), locale: Locale = .autoupdatingCurrent) {
        self.session = session
        self.locale = locale
    }

    static func format(_ value: Double, locale: Locale, maximumFractionDigits: Int) -> String {
        let formatter = NumberFormatter()
        formatter.locale = locale
        formatter.numberStyle = .decimal
        formatter.maximumFractionDigits = maximumFractionDigits
        if abs(value) >= 1e15 || (abs(value) < 1e-6 && value != 0) {
            formatter.numberStyle = .scientific
            formatter.maximumSignificantDigits = 10
        }
        return formatter.string(from: NSNumber(value: value)) ?? String(value)
    }

    /// `12*(3+4)` as `12 × (3 + 4)`.
    static func displayExpression(_ expression: String) -> String {
        var result = ""
        for character in expression where !character.isWhitespace {
            switch character {
            case "·", "*", "×": result += " × "
            case "/", "÷": result += " ÷ "
            case "+": result += " + "
            case "-", "–", "−":
                // A sign stays with its number.
                if let last = result.last, last.isNumber || last == ")" || last == "%" {
                    result += " − "
                } else {
                    result += "−"
                }
            default: result.append(character)
            }
        }
        return result.replacingOccurrences(of: "  ", with: " ").trimmingCharacters(in: .whitespaces)
    }

    private static func makeSession() -> URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 4
        configuration.httpAdditionalHeaders = ["User-Agent": "OpenArc (instant answers)"]
        configuration.requestCachePolicy = .returnCacheDataElseLoad
        configuration.urlCache = URLCache(memoryCapacity: 2_000_000, diskCapacity: 0)
        return URLSession(configuration: configuration)
    }

    private static func encoded(_ text: String) -> String {
        text.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed.subtracting(.init(charactersIn: "&=+?/#")))
            ?? text
    }

    func localAnswer(for query: String) -> BrowserInstantAnswer? {
        switch coreInstantAnswerQuery(text: query) {
        case .calculation(let expression, let value)?:
            let result = Self.format(value, locale: locale, maximumFractionDigits: 10)
            return BrowserInstantAnswer(
                kind: .calculation,
                title: result,
                subtitle: Self.displayExpression(expression),
                symbolName: "equal",
                copyText: result,
            )
        case .conversion(let amount, let value, let fromUnit, let toUnit)?:
            let result = "\(Self.format(value, locale: locale, maximumFractionDigits: 6)) \(toUnit)"
            return BrowserInstantAnswer(
                kind: .conversion,
                title: result,
                subtitle: "\(Self.format(amount, locale: locale, maximumFractionDigits: 6)) \(fromUnit)",
                symbolName: "arrow.left.arrow.right",
                copyText: Self.format(value, locale: locale, maximumFractionDigits: 6),
            )
        default:
            return nil
        }
    }

    /// A picture an answer names, such as an encyclopedia entry's.
    func pictureData(from url: URL) async -> Data? {
        guard let (data, response) = try? await session.data(from: url),
              (response as? HTTPURLResponse)?.statusCode == 200
        else { return nil }
        return data
    }

    func networkAnswerKind(for query: String) -> BrowserInstantAnswer.Kind? {
        switch coreInstantAnswerQuery(text: query) {
        case .currency?: .currency
        case .weather?: .weather
        case .flight?: .flight
        case .lookup?: .encyclopedia
        default: nil
        }
    }

    func answer(for query: String) async -> BrowserInstantAnswer? {
        if let local = localAnswer(for: query) {
            return local
        }
        switch coreInstantAnswerQuery(text: query) {
        case .currency(let amount, let fromCode, let toCode)?:
            return await currency(amount: amount, from: fromCode, to: toCode)
        case .weather(let place)?:
            return await weather(place: place)
        case .flight(let code)?:
            return await flight(code: code)
        case .lookup(let text)?:
            return await encyclopedia(text: text)
        default:
            return nil
        }
    }

    private func json(_ urlString: String) async -> [String: Any]? {
        guard let url = URL(string: urlString),
              let (data, response) = try? await session.data(from: url),
              (response as? HTTPURLResponse)?.statusCode == 200
        else { return nil }
        return try? JSONSerialization.jsonObject(with: data) as? [String: Any]
    }

    // MARK: Currency

    private func currency(amount: Double, from: String, to: String) async -> BrowserInstantAnswer? {
        guard let object = await json("https://open.er-api.com/v6/latest/\(from)"),
              object["result"] as? String == "success",
              let rate = (object["rates"] as? [String: Any])?[to] as? Double
        else { return nil }
        let value = amount * rate
        let formatter = NumberFormatter()
        formatter.locale = locale
        formatter.numberStyle = .currency
        formatter.currencyCode = to
        formatter.maximumFractionDigits = to == "BTC" ? 8 : 2
        let result = formatter.string(from: NSNumber(value: value)) ?? "\(value) \(to)"
        formatter.currencyCode = from
        formatter.maximumFractionDigits = from == "BTC" ? 8 : 2
        let original = formatter.string(from: NSNumber(value: amount)) ?? "\(amount) \(from)"
        let name = locale.localizedString(forCurrencyCode: from) ?? from
        return BrowserInstantAnswer(
            kind: .currency,
            title: result,
            subtitle: "\(original) · \(name)",
            source: "ExchangeRate-API",
            symbolName: "dollarsign.arrow.circlepath",
            copyText: Self.format(value, locale: locale, maximumFractionDigits: 2),
        )
    }

    // MARK: Weather

    /// Without a place, the city of the Mac's time zone, which needs no
    /// permission to know.
    private func weather(place: String?) async -> BrowserInstantAnswer? {
        let name = place ?? TimeZone.current.identifier.split(separator: "/").last.map {
            $0.replacingOccurrences(of: "_", with: " ")
        }
        guard let name, !name.isEmpty else { return nil }
        let language = locale.language.languageCode?.identifier ?? "en"
        guard let geocoded = await json(
            "https://geocoding-api.open-meteo.com/v1/search?count=1&language=\(language)&name=\(Self.encoded(name))",
        ),
              let first = (geocoded["results"] as? [[String: Any]])?.first,
              let latitude = first["latitude"] as? Double, let longitude = first["longitude"] as? Double
        else { return nil }
        let city = first["name"] as? String ?? name
        // The temperature unit chosen in System Settings, else the region's.
        let probe = MeasurementFormatter()
        probe.locale = locale
        let fahrenheit = probe.string(from: Measurement(value: 0, unit: UnitTemperature.celsius)).contains("F")
        let unit = fahrenheit ? "&temperature_unit=fahrenheit" : ""
        guard let forecast = await json(
            "https://api.open-meteo.com/v1/forecast?latitude=\(latitude)&longitude=\(longitude)"
                + "&current=temperature_2m,weather_code,is_day&daily=temperature_2m_max,temperature_2m_min"
                + "&timezone=auto&forecast_days=1\(unit)",
        ),
              let current = forecast["current"] as? [String: Any],
              let temperature = current["temperature_2m"] as? Double,
              let code = current["weather_code"] as? Int
        else { return nil }
        let isDay = (current["is_day"] as? Int ?? 1) == 1
        let daily = forecast["daily"] as? [String: Any]
        let high = (daily?["temperature_2m_max"] as? [Double])?.first
        let low = (daily?["temperature_2m_min"] as? [Double])?.first
        let condition = BrowserWeatherCondition(code: code, isDay: isDay)
        var subtitle = city
        if let high, let low {
            subtitle += " · " + BrowserStrings.instantAnswerHighLow(
                "\(Int(high.rounded()))°",
                low: "\(Int(low.rounded()))°",
            )
        }
        return BrowserInstantAnswer(
            kind: .weather,
            title: "\(Int(temperature.rounded()))° \(condition.title)",
            subtitle: subtitle,
            source: "Open-Meteo",
            symbolName: condition.symbolName,
        )
    }

    // MARK: Flight

    private func flight(code: String) async -> BrowserInstantAnswer? {
        guard let object = await json("https://api.adsbdb.com/v0/callsign/\(code)"),
              let route = (object["response"] as? [String: Any])?["flightroute"] as? [String: Any],
              let origin = route["origin"] as? [String: Any],
              let destination = route["destination"] as? [String: Any]
        else { return nil }
        let airline = (route["airline"] as? [String: Any])?["name"] as? String
        let callsign = route["callsign_iata"] as? String ?? code
        let icao = route["callsign_icao"] as? String ?? code
        func place(_ airport: [String: Any]) -> String {
            let city = airport["municipality"] as? String ?? airport["name"] as? String ?? ""
            let code = airport["iata_code"] as? String ?? airport["icao_code"] as? String ?? ""
            return code.isEmpty ? city : "\(city) (\(code))"
        }
        return BrowserInstantAnswer(
            kind: .flight,
            title: [callsign, airline].compactMap(\.self).joined(separator: " · "),
            subtitle: "\(place(origin)) → \(place(destination))",
            source: "adsbdb",
            symbolName: "airplane",
            openURL: URL(string: "https://www.flightaware.com/live/flight/\(icao)"),
        )
    }

    // MARK: Encyclopedia

    /// The entry whose title is the typed text, in the language it is typed
    /// in: Cyrillic in Russian, else English.
    private func encyclopedia(text: String) async -> BrowserInstantAnswer? {
        let language = text.unicodeScalars.contains { (0x0400...0x04FF).contains($0.value) } ? "ru" : "en"
        let host = "https://\(language).wikipedia.org"
        guard let url = URL(
            string: "\(host)/w/api.php?action=opensearch&limit=1&namespace=0&format=json&search=\(Self.encoded(text))",
        ),
              let (data, _) = try? await session.data(from: url),
              let list = try? JSONSerialization.jsonObject(with: data) as? [Any],
              list.count > 1, let title = (list[1] as? [String])?.first,
              title.compare(text, options: [.caseInsensitive, .diacriticInsensitive]) == .orderedSame
        else { return nil }
        let path = title.replacingOccurrences(of: " ", with: "_")
        guard let summary = await json("\(host)/api/rest_v1/page/summary/\(Self.encoded(path))"),
              summary["type"] as? String == "standard"
        else { return nil }
        let description = summary["description"] as? String
            ?? (summary["extract"] as? String).map { String($0.prefix(140)) }
        guard let description, !description.isEmpty else { return nil }
        let image = (summary["thumbnail"] as? [String: Any])?["source"] as? String
        let page = ((summary["content_urls"] as? [String: Any])?["desktop"] as? [String: Any])?["page"] as? String
        return BrowserInstantAnswer(
            kind: .encyclopedia,
            title: summary["title"] as? String ?? title,
            subtitle: description.prefix(1).uppercased() + description.dropFirst(),
            source: "Wikipedia",
            symbolName: "book.closed",
            imageURL: image.flatMap(URL.init(string:)),
            openURL: URL(string: page ?? "\(host)/wiki/\(path)"),
        )
    }
}

// MARK: - BrowserWeatherCondition

/// A WMO weather code as words and a symbol.
struct BrowserWeatherCondition: Equatable {
    let title: String
    let symbolName: String

    init(code: Int, isDay: Bool) {
        switch code {
        case 0:
            self.title = BrowserStrings.weatherClear
            self.symbolName = isDay ? "sun.max.fill" : "moon.stars.fill"
        case 1, 2:
            self.title = BrowserStrings.weatherPartlyCloudy
            self.symbolName = isDay ? "cloud.sun.fill" : "cloud.moon.fill"
        case 3:
            self.title = BrowserStrings.weatherCloudy
            self.symbolName = "cloud.fill"
        case 45, 48:
            self.title = BrowserStrings.weatherFog
            self.symbolName = "cloud.fog.fill"
        case 51...57:
            self.title = BrowserStrings.weatherDrizzle
            self.symbolName = "cloud.drizzle.fill"
        case 61...67, 80...82:
            self.title = BrowserStrings.weatherRain
            self.symbolName = "cloud.rain.fill"
        case 71...77, 85, 86:
            self.title = BrowserStrings.weatherSnow
            self.symbolName = "cloud.snow.fill"
        case 95...99:
            self.title = BrowserStrings.weatherThunderstorm
            self.symbolName = "cloud.bolt.rain.fill"
        default:
            self.title = BrowserStrings.weatherCloudy
            self.symbolName = "cloud.fill"
        }
    }
}
