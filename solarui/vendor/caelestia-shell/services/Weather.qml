pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import Caelestia
import Caelestia.Config
import Caelestia.I18n
import qs.utils

Singleton {
    id: root

    property string city
    property string loc
    property var cc
    property list<var> forecast
    property list<var> hourlyForecast

    property bool citiesLoaded: false
    property string pendingCoords

    readonly property string icon: cc ? Icons.getWeatherIcon(cc.weatherCode) : "cloud_alert"
    readonly property string description: cc?.weatherDesc ?? Tr.tr("No weather")
    readonly property string temp: formatTemp(cc?.tempC)
    readonly property string feelsLike: formatTemp(cc?.feelsLikeC)
    readonly property int humidity: cc?.humidity ?? 0
    readonly property real windSpeed: cc?.windSpeed ?? 0
    readonly property string sunrise: cc ? Qt.formatDateTime(new Date(cc.sunrise), GlobalConfig.services.useTwelveHourClock ? "h:mm A" : "h:mm") : "--:--"
    readonly property string sunset: cc ? Qt.formatDateTime(new Date(cc.sunset), GlobalConfig.services.useTwelveHourClock ? "h:mm A" : "h:mm") : "--:--"

    readonly property var cachedCities: new Map()

    function formatTemp(temp: var): string {
        return GlobalConfig.services.useFahrenheit ? `${temp !== undefined ? Math.round(toFahrenheit(temp)) : "--"}°F` : `${temp !== undefined ? Math.round(temp) : "--"}°C`;
    }

    function reload(): void {
        const configLocation = GlobalConfig.services.weatherLocation;

        if (configLocation) {
            if (configLocation.indexOf(",") !== -1 && !isNaN(parseFloat(configLocation.split(",")[0]))) {
                loc = configLocation;
                fetchCityFromCoords(configLocation);
            } else {
                fetchCoordsFromCity(configLocation);
            }
        } else {
            // Privacy invariant: do NOT perform silent plaintext http://ip-api.com geolocation.
            // Weather queries only run when the user explicitly configures services.weatherLocation.
            return;
        }
    }

    function fixCityName(cityName: string): string {
        if (!cityName)
            return "";
        const mapping = {
            // Polish
            "Poznan": "Poznań",
            "Wroclaw": "Wrocław",
            "Krakow": "Kraków",
            "Gdansk": "Gdańsk",
            "Lodz": "Łódź",
            "Rzeszow": "Rzeszów",
            "Torun": "Toruń",
            "Bialystok": "Białystok",
            "Czestochowa": "Częstochowa",
            "Plock": "Płock",
            "Ruda Slaska": "Ruda Śląska",
            "Dabrowa Gornicza": "Dąbrowa Górnicza",
            "Elblag": "Elbląg",
            "Gorzow Wielkopolski": "Gorzów Wielkopolski",
            "Zielona Gora": "Zielona Góra",
            "Slupsk": "Słupsk",

            // German
            "Munchen": "München",
            "Koln": "Köln",
            "Dusseldorf": "Düsseldorf",
            "Nurnberg": "Nürnberg",

            // French & Spanish & Portuguese
            "Sao Paulo": "São Paulo",
            "Montreal": "Montréal",
            "Quebec": "Québec",
            "Bogota": "Bogotá",
            "Medellin": "Medellín",
            "Cordoba": "Córdoba",

            // Turkish
            "Istanbul": "İstanbul",
            "Izmir": "İzmir",

            // Scandinavian & others
            "Malmo": "Malmö",
            "Goteborg": "Göteborg",
            "Zurich": "Zürich",
            "Geneve": "Genève"
        };
        return mapping[cityName] || cityName;
    }

    function cacheCity(coords: string, cityName: string): void {
        cachedCities.set(coords, cityName);
        citiesSaveTimer.restart();
    }

    function fetchCityFromCoords(coords: string): void {
        if (cachedCities.has(coords)) {
            city = cachedCities.get(coords);
            return;
        }

        // Defer until cache is loaded
        if (!citiesLoaded) {
            pendingCoords = coords;
            return;
        }

        const [lat, lon] = coords.split(",").map(s => s.trim());
        const lang = Qt.locale().name.split("_")[0] || "en";

        const nominatimUrl = `https://nominatim.openstreetmap.org/reverse?lat=${lat}&lon=${lon}&format=geocodejson&accept-language=${lang}`;
        const nominatimHeaders = {
            "User-Agent": `caelestia-shell/${CUtils.version} (+https://github.com/caelestia-dots/shell)`
        };

        Requests.get(nominatimUrl, text => {
            let geo;
            try {
                geo = JSON.parse(text).features?.[0]?.properties.geocoding;
            } catch (error) {
                console.warn(lc, `Unable to parse response from nominatim: ${error}`);
                city = qsTr("Unknown City");
                return;
            }

            if (geo) {
                const geoCity = geo.type === "city" ? geo.name : geo.city;
                if (geoCity) {
                    city = fixCityName(geoCity);
                    cacheCity(coords, city);
                    return;
                }
            }

            console.warn(lc, "No locality in nominatim response");
            city = qsTr("Unknown City");
        }, error => {
            console.warn(lc, `Nominatim request failed: ${error}`);
            city = qsTr("Unknown City");
        }, nominatimHeaders);
    }

    function fetchCoordsFromCity(cityName: string): void {
        const lang = Qt.locale().name.split("_")[0] || "en";
        const url = `https://geocoding-api.open-meteo.com/v1/search?name=${encodeURIComponent(cityName)}&count=1&language=${lang}&format=json`;

        Requests.get(url, text => {
            let json;
            try {
                json = JSON.parse(text);
            } catch (error) {
                console.warn(lc, `Unable to parse geocoding response: ${error}`);
                return;
            }
            if (json && json.results && json.results.length > 0) {
                const result = json.results[0];
                loc = result.latitude + "," + result.longitude;
                city = fixCityName(result.name);
            } else {
                loc = "";
                console.warn(lc, `No geocoding result for city: ${cityName}`);
            }
        });
    }

    function fetchWeatherData(): void {
        const url = getWeatherUrl();
        if (url === "")
            return;

        Requests.get(url, text => {
            let json;
            try {
                json = JSON.parse(text);
            } catch (error) {
                console.warn(lc, `Unable to parse weather response: ${error}`);
                return;
            }
            if (!json || !json.current || !json.daily)
                return;

            const sunriseStr = Array.isArray(json.daily.sunrise) && typeof json.daily.sunrise[0] === "string"
                ? json.daily.sunrise[0].replace("T", " ")
                : "";
            const sunsetStr = Array.isArray(json.daily.sunset) && typeof json.daily.sunset[0] === "string"
                ? json.daily.sunset[0].replace("T", " ")
                : "";

            cc = {
                weatherCode: json.current.weather_code,
                weatherDesc: getWeatherCondition(json.current.weather_code),
                tempC: json.current.temperature_2m,
                feelsLikeC: json.current.apparent_temperature,
                humidity: json.current.relative_humidity_2m,
                windSpeed: json.current.wind_speed_10m,
                isDay: json.current.is_day,
                sunrise: sunriseStr,
                sunset: sunsetStr
            };

            const forecastList = [];
            const dailyTimes = Array.isArray(json.daily.time) ? json.daily.time : [];
            const dailyMax = Array.isArray(json.daily.temperature_2m_max) ? json.daily.temperature_2m_max : [];
            const dailyMin = Array.isArray(json.daily.temperature_2m_min) ? json.daily.temperature_2m_min : [];
            const dailyCode = Array.isArray(json.daily.weather_code) ? json.daily.weather_code : [];
            for (let i = 0; i < dailyTimes.length; i++) {
                if (typeof dailyTimes[i] !== "string")
                    continue;
                forecastList.push({
                    date: dailyTimes[i].replace(/-/g, "/"),
                    maxTempC: dailyMax[i],
                    minTempC: dailyMin[i],
                    weatherCode: dailyCode[i],
                    icon: Icons.getWeatherIcon(dailyCode[i])
                });
            }
            forecast = forecastList;

            const hourlyList = [];
            const now = new Date();
            const hourlyTimes = json.hourly && Array.isArray(json.hourly.time) ? json.hourly.time : [];
            const hourlyTemp = json.hourly && Array.isArray(json.hourly.temperature_2m) ? json.hourly.temperature_2m : [];
            const hourlyPrecip = json.hourly && Array.isArray(json.hourly.precipitation_probability) ? json.hourly.precipitation_probability : [];
            const hourlyCode = json.hourly && Array.isArray(json.hourly.weather_code) ? json.hourly.weather_code : [];
            for (let i = 0; i < hourlyTimes.length; i++) {
                if (typeof hourlyTimes[i] !== "string")
                    continue;
                const time = new Date(hourlyTimes[i].replace("T", " "));

                if (time < now)
                    continue;

                hourlyList.push({
                    timestamp: hourlyTimes[i],
                    hour: time.getHours(),
                    tempC: Math.round(hourlyTemp[i]),
                    precipChance: hourlyPrecip[i],
                    weatherCode: hourlyCode[i],
                    icon: Icons.getWeatherIcon(hourlyCode[i])
                });
            }
            hourlyForecast = hourlyList;
        });
    }

    function toFahrenheit(celsius: real): real {
        return celsius * 9 / 5 + 32;
    }

    function getWeatherUrl(): string {
        if (!loc || loc.indexOf(",") === -1)
            return "";

        const [lat, lon] = loc.split(",").map(s => s.trim());
        const baseUrl = "https://api.open-meteo.com/v1/forecast";
        const params = ["latitude=" + lat, "longitude=" + lon, "hourly=weather_code,temperature_2m,precipitation_probability", "daily=weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset", "current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,wind_speed_10m", "timezone=auto", "forecast_days=7"];

        return baseUrl + "?" + params.join("&");
    }

    function getWeatherCondition(code: string): string {
        const conditions = {
            "0": qsTr("Clear"),
            "1": qsTr("Clear"),
            "2": qsTr("Partly cloudy"),
            "3": qsTr("Overcast"),
            "45": qsTr("Fog"),
            "48": qsTr("Fog"),
            "51": qsTr("Drizzle"),
            "53": qsTr("Drizzle"),
            "55": qsTr("Drizzle"),
            "56": qsTr("Freezing drizzle"),
            "57": qsTr("Freezing drizzle"),
            "61": qsTr("Light rain"),
            "63": qsTr("Rain"),
            "65": qsTr("Heavy rain"),
            "66": qsTr("Light rain"),
            "67": qsTr("Heavy rain"),
            "71": qsTr("Light snow"),
            "73": qsTr("Snow"),
            "75": qsTr("Heavy snow"),
            "77": qsTr("Snow"),
            "80": qsTr("Light rain"),
            "81": qsTr("Rain"),
            "82": qsTr("Heavy rain"),
            "85": qsTr("Light snow showers"),
            "86": qsTr("Heavy snow showers"),
            "95": qsTr("Thunderstorm"),
            "96": qsTr("Thunderstorm with hail"),
            "99": qsTr("Thunderstorm with hail")
        };
        return conditions[code] || qsTr("Unknown");
    }

    onLocChanged: fetchWeatherData()
    onCitiesLoadedChanged: {
        if (!citiesLoaded || !pendingCoords)
            return;

        const coords = pendingCoords;
        pendingCoords = "";
        fetchCityFromCoords(coords);
    }

    Connections {
        function onWeatherLocationChanged(): void {
            root.reload();
        }

        target: GlobalConfig.services
    }

    Timer {
        interval: 3600000 // 1 hour
        running: true
        repeat: true
        onTriggered: fetchWeatherData()
    }

    Timer {
        id: citiesSaveTimer

        interval: 1000
        onTriggered: {
            if (!root.citiesLoaded)
                return;

            const data = {};
            root.cachedCities.forEach((cityName, coords) => data[coords] = cityName);
            citiesStorage.setText(JSON.stringify(data));
        }
    }

    ElapsedTimer {
        id: timer
    }

    FileView {
        id: citiesStorage

        printErrors: false
        path: `${Paths.cache}/cities.json`
        onLoaded: {
            try {
                const data = JSON.parse(text());
                for (const [coords, cityName] of Object.entries(data))
                    if (!root.cachedCities.has(coords))
                        root.cachedCities.set(coords, cityName);
            } catch (error) {
                console.warn(lc, `Unable to parse cached cities: ${error}`);
            }

            root.citiesLoaded = true;
        }
        onLoadFailed: err => {
            root.citiesLoaded = true;
            if (err === FileViewError.FileNotFound)
                Qt.callLater(() => setText("{}"));
            else
                console.warn(lc, `Unable to load cached cities: ${err}`);
        }
    }

    LoggingCategory {
        id: lc

        name: "caelestia.qml.services.weather"
        defaultLogLevel: LoggingCategory.Info
    }
}
