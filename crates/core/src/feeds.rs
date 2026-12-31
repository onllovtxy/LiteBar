//! Parsers for the few things that come from the network, and for Steam's own files.
use crate::date::Date;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Town {
    pub name: String,
    pub region: String,
    pub lat: f64,
    pub lon: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub adcode: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub qweather_id: String,
}

/// What to ask for a town, until there is an answer: as it was typed, and then with the comma that has to stand before
/// a state or a country. `Auburn Washington` alone finds nothing, and `New York` must not be taken apart.
pub fn town_names(typed: &str) -> Vec<String> {
    let words: Vec<&str> = typed.split_whitespace().collect();
    let apart = if typed.contains(',') { 0 } else { words.len().saturating_sub(1).min(3) };
    let with_comma = (1..=apart).map(|n| words.split_at(words.len() - n)).map(|(town, region)| format!("{}, {}", town.join(" "), region.join(" ")));
    std::iter::once(words.join(" ")).chain(with_comma).collect()
}

/// Open-Meteo's geocoding answer: every town of that name, so the user can pick. Its order puts any county seat before
/// a larger town, and dams and hills are in it as well. Here real places come first, those with just this name, by size.
pub fn towns(json: &str, typed: &str) -> Vec<Town> {
    use crate::search::plain;
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let s = |x: &Value, k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let name = plain(typed.split(',').next().unwrap_or_default().trim());
    let mut all: Vec<_> = v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let region = [s(t, "admin1"), s(t, "country")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
            let town = Town { name: s(t, "name"), region, lat: t["latitude"].as_f64()?, lon: t["longitude"].as_f64()?, adcode: String::new(), qweather_id: String::new() };
            let kind = s(t, "feature_code");
            let place = kind.is_empty() || kind.starts_with("PPL");
            Some(((!place, plain(&town.name) != name, std::cmp::Reverse(t["population"].as_u64().unwrap_or(0))), town))
        })
        .collect();
    all.sort_by_key(|t| t.0);
    all.into_iter().map(|t| t.1).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Clear,
    Partly,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
}

pub fn sky(code: i64) -> Sky {
    match code {
        0 | 1 => Sky::Clear,
        2 => Sky::Partly,
        45 | 48 => Sky::Fog,
        51..=67 | 80..=82 => Sky::Rain,
        71..=77 | 85 | 86 => Sky::Snow,
        95.. => Sky::Storm,
        _ => Sky::Cloudy,
    }
}

/// Map Chinese Amap weather description strings to a `Sky` icon category.
pub fn amap_sky(desc: &str) -> Sky {
    if desc.contains('雷') || desc.contains('雹') || desc.contains("龙卷") {
        Sky::Storm
    } else if desc.contains('雪') || desc.contains("冻雨") {
        Sky::Snow
    } else if desc.contains('雨') {
        Sky::Rain
    } else if desc.contains('雾') || desc.contains('霾') || desc.contains('沙') || desc.contains('尘') {
        Sky::Fog
    } else if desc.contains('晴') && (desc.contains("多云") || desc.contains('阴') || desc.contains('间')) || desc.contains("少云") {
        Sky::Partly
    } else if desc.contains('晴') {
        Sky::Clear
    } else {
        Sky::Cloudy
    }
}

fn amap_str<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

fn amap_num(v: &Value, keys: &[&str]) -> Option<f32> {
    keys.iter().find_map(|k| match v.get(*k) {
        Some(Value::String(s)) => s.trim().parse::<f32>().ok(),
        Some(Value::Number(n)) => n.as_f64().map(|x| x as f32),
        _ => None,
    })
}

fn amap_center(s: &str) -> (f64, f64) {
    let Some((lon, lat)) = s.split_once(',') else { return (0.0, 0.0) };
    (lat.trim().parse().unwrap_or(0.0), lon.trim().parse().unwrap_or(0.0))
}

fn amap_moment(s: &str) -> Option<(Date, i64)> {
    let (day, time) = s.trim().split_once([' ', 'T'])?;
    let mut parts = time.split(':');
    let h: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some((Date::parse(day)?, h * 60 + m))
}

fn amap_error(v: &Value) -> String {
    let info = amap_str(v, "info");
    if info.is_empty() {
        "Amap API error".into()
    } else {
        info.into()
    }
}

/// Parse Amap `v3/config/district` JSON into selectable cities/districts.
pub fn amap_towns(json: &str) -> Result<Vec<Town>, String> {
    let v: Value = serde_json::from_str(json).map_err(|_| "Invalid response".to_string())?;
    if amap_str(&v, "status") != "1" {
        return Err(amap_error(&v));
    }
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push = |node: &Value, parent: &str| {
        let level = amap_str(node, "level");
        if matches!(level, "country" | "street") {
            return;
        }
        let name = amap_str(node, "name");
        let adcode = amap_str(node, "adcode");
        if name.is_empty() || adcode.is_empty() || !seen.insert(adcode.to_string()) {
            return;
        }
        let (lat, lon) = amap_center(amap_str(node, "center"));
        let region = if parent.is_empty() { adcode.to_string() } else { format!("{parent} · {adcode}") };
        out.push(Town { name: name.into(), region, lat, lon, adcode: adcode.into(), qweather_id: String::new() });
    };
    fn walk(list: &[Value], parent: &str, push: &mut impl FnMut(&Value, &str)) {
        for node in list {
            let level = amap_str(node, "level");
            let name = amap_str(node, "name");
            let children = node["districts"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            // Include cities, districts, and provinces without breaking municipalities.
            if matches!(level, "city" | "district") || (level == "province" && children.is_empty()) {
                push(node, parent);
            } else if level == "province" && !name.is_empty() {
                push(node, parent);
            }
            let next_parent = if matches!(level, "province" | "city") { name } else { parent };
            if !children.is_empty() {
                walk(children, next_parent, push);
            }
        }
    }
    if let Some(list) = v["districts"].as_array() {
        walk(list, "", &mut push);
    }
    Ok(out)
}

/// Parse Amap `v3/geocode/regeo` JSON into a `Town` with `adcode`.
pub fn amap_regeo(json: &str, lat: f64, lon: f64) -> Result<Option<Town>, String> {
    let v: Value = serde_json::from_str(json).map_err(|_| "Invalid response".to_string())?;
    if amap_str(&v, "status") != "1" {
        return Err(amap_error(&v));
    }
    let ac = &v["regeocode"]["addressComponent"];
    let adcode = amap_str(ac, "adcode");
    if adcode.is_empty() {
        return Ok(None);
    }
    let province = amap_str(ac, "province");
    let city = amap_str(ac, "city");
    let district = amap_str(ac, "district");
    let name = if !district.is_empty() {
        district
    } else if !city.is_empty() {
        city
    } else if !province.is_empty() {
        province
    } else {
        adcode
    };
    let mut parts: Vec<&str> = Vec::new();
    for p in [province, city] {
        if !p.is_empty() && p != name && !parts.contains(&p) {
            parts.push(p);
        }
    }
    parts.push(adcode);
    Ok(Some(Town { name: name.into(), region: parts.join(" · "), lat, lon, adcode: adcode.into(), qweather_id: String::new() }))
}

fn amap_wind(dir: &str, power: &str) -> Option<String> {
    let dir = dir.trim();
    let power = power.trim();
    let level = if power.is_empty() {
        String::new()
    } else if power.ends_with('级') {
        power.to_string()
    } else {
        format!("{power}级")
    };
    let heading = if dir.is_empty() || dir == "无风向" {
        String::new()
    } else if dir.ends_with('风') {
        dir.to_string()
    } else {
        format!("{dir}风")
    };
    match (heading.is_empty(), level.is_empty()) {
        (true, true) => None,
        (true, false) => Some(level),
        (false, true) => Some(heading),
        (false, false) => Some(format!("{heading} {level}")),
    }
}

/// Parse Amap `v3/weather/weatherInfo` (`extensions=base`, plus optional `extensions=all`).
pub fn amap_weather(base_json: &str, forecast_json: Option<&str>) -> Result<Weather, String> {
    let base: Value = serde_json::from_str(base_json).map_err(|_| "Invalid response".to_string())?;
    if amap_str(&base, "status") != "1" {
        return Err(amap_error(&base));
    }
    let live = base["lives"].as_array().and_then(|a| a.first()).ok_or_else(|| "No weather data".to_string())?;
    let temp = amap_num(live, &["temperature_float", "temperature"]).ok_or_else(|| "Missing temperature".to_string())?;
    let humidity = amap_num(live, &["humidity_float", "humidity"]).unwrap_or(0.0);
    let desc = amap_str(live, "weather");
    let at = amap_moment(amap_str(live, "reporttime")).unwrap_or((Date::new(2026, 1, 1), 12 * 60));
    let day = (6 * 60..18 * 60).contains(&at.1);
    let wind_text = amap_wind(amap_str(live, "winddirection"), amap_str(live, "windpower"));

    let mut days = Vec::new();
    if let Some(fj) = forecast_json {
        if let Ok(fv) = serde_json::from_str::<Value>(fj) {
            if amap_str(&fv, "status") == "1" {
                if let Some(casts) = fv["forecasts"].as_array().and_then(|a| a.first()).and_then(|f| f["casts"].as_array()) {
                    for c in casts {
                        let Some(date) = Date::parse(amap_str(c, "date")) else { continue };
                        let Some(t_day) = amap_num(c, &["daytemp_float", "daytemp"]) else { continue };
                        let Some(t_night) = amap_num(c, &["nighttemp_float", "nighttemp"]) else { continue };
                        let (low, high) = if t_night <= t_day { (t_night, t_day) } else { (t_day, t_night) };
                        let dw = amap_str(c, "dayweather");
                        let nw = amap_str(c, "nightweather");
                        let label = if !dw.is_empty() { dw } else { nw };
                        days.push(Day {
                            date,
                            low,
                            high,
                            sky: amap_sky(label),
                            rain: 0.0,
                            uv: None,
                            sun: None,
                            desc: (!label.is_empty()).then(|| label.to_string()),
                        });
                    }
                }
            }
        }
    }

    Ok(Weather {
        at,
        temp,
        feels: None,
        wind: 0.0,
        wind_text,
        weather_text: (!desc.is_empty()).then(|| desc.to_string()),
        humidity,
        sky: amap_sky(desc),
        day,
        air: None,
        air_text: None,
        hours: Vec::new(),
        days,
    })
}

/// Map QWeather icon codes (falling back to Chinese weather text) to `Sky`.
pub fn qweather_sky(icon: &str, text: &str) -> Sky {
    match icon.trim().parse::<u32>() {
        Ok(100 | 150) => Sky::Clear,
        Ok(101..=103 | 151..=153) => Sky::Partly,
        Ok(104) => Sky::Cloudy,
        Ok(302..=304) => Sky::Storm,
        Ok(300..=399) => Sky::Rain,
        Ok(400..=499) => Sky::Snow,
        Ok(500..=515) => Sky::Fog,
        _ => amap_sky(text),
    }
}

fn qweather_error(v: &Value) -> String {
    if let Some(detail) = v["error"]["detail"].as_str().filter(|s| !s.trim().is_empty()) {
        return detail.trim().to_string();
    }
    if let Some(title) = v["error"]["title"].as_str().filter(|s| !s.trim().is_empty()) {
        return title.trim().to_string();
    }
    let code = amap_str(v, "code");
    match code {
        "401" => "Invalid QWeather API key".into(),
        "402" => "QWeather quota exceeded".into(),
        "403" => "QWeather access denied".into(),
        "404" => "City not found".into(),
        "" => "QWeather API error".into(),
        c => format!("QWeather error {c}"),
    }
}

fn hhmm(s: &str) -> Option<i64> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m): (i64, i64) = (h.parse().ok()?, m.get(..2)?.parse().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}

/// Parse QWeather GeoAPI v2 `/geo/v2/city/lookup` JSON into selectable cities.
pub fn qweather_towns(json: &str) -> Result<Vec<Town>, String> {
    let v: Value = serde_json::from_str(json).map_err(|_| "Invalid response".to_string())?;
    let code = amap_str(&v, "code");
    if code == "404" {
        return Ok(Vec::new());
    }
    if code != "200" {
        return Err(qweather_error(&v));
    }
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for loc in v["location"].as_array().into_iter().flatten() {
        let name = amap_str(loc, "name");
        let id = amap_str(loc, "id");
        if name.is_empty() || id.is_empty() || !seen.insert(id.to_string()) {
            continue;
        }
        let lat = amap_str(loc, "lat").parse::<f64>().unwrap_or(0.0);
        let lon = amap_str(loc, "lon").parse::<f64>().unwrap_or(0.0);
        let adm1 = amap_str(loc, "adm1");
        let adm2 = amap_str(loc, "adm2");
        let country = amap_str(loc, "country");
        let mut parts: Vec<&str> = Vec::new();
        for p in [adm1, adm2, country] {
            if !p.is_empty() && p != name && !parts.contains(&p) && !(p == "中国" && !parts.is_empty()) {
                parts.push(p);
            }
        }
        out.push(Town { name: name.into(), region: parts.join(" · "), lat, lon, adcode: String::new(), qweather_id: id.into() });
    }
    Ok(out)
}

/// Parse QWeather Air Quality v1 (`/airquality/v1/current/{lat}/{lon}`) or legacy `/v7/air/now`.
pub fn qweather_air(json: &str) -> Option<(String, bool)> {
    let v: Value = serde_json::from_str(json).ok()?;
    if let Some(indexes) = v["indexes"].as_array() {
        let pick = indexes
            .iter()
            .find(|x| amap_str(x, "code") == "cn-mee")
            .or_else(|| indexes.iter().find(|x| amap_str(x, "code") == "us-epa"))
            .or_else(|| indexes.iter().find(|x| amap_str(x, "code") == "qaqi"))
            .or_else(|| indexes.first())?;
        let aqi = amap_num(pick, &["aqi"])?;
        let cat = amap_str(pick, "category");
        let level = amap_str(pick, "level").parse::<u32>().unwrap_or(0);
        let warn = level >= 3 || aqi > 100.0;
        let label = if cat.is_empty() { format!("{aqi:.0}") } else { format!("{aqi:.0} {cat}") };
        return Some((label, warn));
    }
    if amap_str(&v, "code") == "200" {
        let now = v.get("now")?;
        let aqi = amap_num(now, &["aqi"])?;
        let cat = amap_str(now, "category");
        let warn = aqi > 100.0;
        let label = if cat.is_empty() { format!("{aqi:.0}") } else { format!("{aqi:.0} {cat}") };
        return Some((label, warn));
    }
    None
}

fn qw_percent(v: f32) -> f32 {
    if (0.0..=1.0).contains(&v) {
        v * 100.0
    } else {
        v
    }
}

/// Parse QWeather Weather API v1 (`/weather/v1/current`, `/hourly`, `/daily`) or legacy `/v7/weather/*` JSON,
/// combined with optional Air Quality v1 (`/airquality/v1/current`) JSON.
pub fn qweather_weather(now_json: &str, hours_json: Option<&str>, days_json: Option<&str>, air_json: Option<&str>) -> Result<Weather, String> {
    let nv: Value = serde_json::from_str(now_json).map_err(|_| "Invalid response".to_string())?;
    if nv.get("error").is_some() {
        return Err(qweather_error(&nv));
    }
    let (temp, feels, wind, humidity, text, icon, at, cur_uv) = if nv.get("temperature").is_some() {
        let temp = amap_num(&nv["temperature"], &["value"]).ok_or_else(|| "Missing temperature".to_string())?;
        let feels = amap_num(&nv["feelsLike"], &["value"]);
        let raw_wind = amap_num(&nv["wind"]["speed"], &["value"]).unwrap_or(0.0);
        let wind = if amap_str(&nv["wind"]["speed"], "unit").eq_ignore_ascii_case("m/s") { raw_wind * 3.6 } else { raw_wind };
        let humidity = amap_num(&nv, &["humidity"]).map(qw_percent).unwrap_or(0.0);
        let text = amap_str(&nv["condition"], "text").to_string();
        let icon = amap_str(&nv["condition"], "code").to_string();
        let at = moment(&nv["validTime"]).or_else(|| moment(&nv["metadata"]["generateTime"])).unwrap_or((Date::new(2026, 1, 1), 12 * 60));
        let cur_uv = amap_num(&nv, &["uvIndex"]);
        (temp, feels, wind, humidity, text, icon, at, cur_uv)
    } else if amap_str(&nv, "code") == "200" {
        let now = nv.get("now").ok_or_else(|| "No weather data".to_string())?;
        let temp = amap_num(now, &["temp"]).ok_or_else(|| "Missing temperature".to_string())?;
        let feels = amap_num(now, &["feelsLike"]);
        let wind = amap_num(now, &["windSpeed"]).unwrap_or(0.0);
        let humidity = amap_num(now, &["humidity"]).unwrap_or(0.0);
        let text = amap_str(now, "text").to_string();
        let icon = amap_str(now, "icon").to_string();
        let at = moment(&now["obsTime"]).or_else(|| moment(&nv["updateTime"])).unwrap_or((Date::new(2026, 1, 1), 12 * 60));
        (temp, feels, wind, humidity, text, icon, at, None)
    } else {
        return Err(qweather_error(&nv));
    };

    let mut days = Vec::new();
    if let Some(dj) = days_json {
        if let Ok(dv) = serde_json::from_str::<Value>(dj) {
            if let Some(list) = dv["days"].as_array() {
                for d in list {
                    let Some(date) = moment(&d["forecastStartTime"])
                        .map(|m| m.0)
                        .or_else(|| Date::parse(amap_str(d, "forecastStartTime").get(..10).unwrap_or("")))
                    else {
                        continue;
                    };
                    let Some(t_min) = amap_num(&d["temperatureMin"], &["value"]) else { continue };
                    let Some(t_max) = amap_num(&d["temperatureMax"], &["value"]) else { continue };
                    let (low, high) = if t_min <= t_max { (t_min, t_max) } else { (t_max, t_min) };
                    let day_cond = if d["daytime"]["condition"].is_object() { &d["daytime"]["condition"] } else { &d["nighttime"]["condition"] };
                    let day_text = amap_str(day_cond, "text");
                    let day_code = amap_str(day_cond, "code");
                    let sun = moment(&d["astro"]["sunrise"]).map(|m| m.1).zip(moment(&d["astro"]["sunset"]).map(|m| m.1)).filter(|(r, s)| r < s);
                    let p_day = amap_num(&d["daytime"]["precipitation"], &["probability"]).map(qw_percent).unwrap_or(0.0);
                    let p_night = amap_num(&d["nighttime"]["precipitation"], &["probability"]).map(qw_percent).unwrap_or(0.0);
                    days.push(Day {
                        date,
                        low,
                        high,
                        sky: qweather_sky(day_code, day_text),
                        rain: p_day.max(p_night),
                        uv: amap_num(d, &["uvIndexMax", "uvIndex"]),
                        sun,
                        desc: (!day_text.is_empty()).then(|| day_text.to_string()),
                    });
                }
            } else if amap_str(&dv, "code") == "200" {
                for d in dv["daily"].as_array().into_iter().flatten() {
                    let Some(date) = Date::parse(amap_str(d, "fxDate")) else { continue };
                    let Some(t_min) = amap_num(d, &["tempMin"]) else { continue };
                    let Some(t_max) = amap_num(d, &["tempMax"]) else { continue };
                    let (low, high) = if t_min <= t_max { (t_min, t_max) } else { (t_max, t_min) };
                    let day_text = amap_str(d, "textDay");
                    let sun = hhmm(amap_str(d, "sunrise")).zip(hhmm(amap_str(d, "sunset"))).filter(|(r, s)| r < s);
                    days.push(Day {
                        date,
                        low,
                        high,
                        sky: qweather_sky(amap_str(d, "iconDay"), day_text),
                        rain: 0.0,
                        uv: amap_num(d, &["uvIndex"]),
                        sun,
                        desc: (!day_text.is_empty()).then(|| day_text.to_string()),
                    });
                }
            }
        }
    }
    if let (Some(first), Some(uv)) = (days.first_mut(), cur_uv) {
        if first.uv.is_none() {
            first.uv = Some(uv);
        }
    }

    let today_sun = days.iter().find(|d| d.date == at.0).and_then(|d| d.sun);
    let is_day_on = |date: Date, m: i64| match days.iter().find(|d| d.date == date).and_then(|d| d.sun).or(today_sun) {
        Some((rise, set)) => m >= rise && m < set,
        None => (6 * 60..18 * 60).contains(&m),
    };

    let mut hours = Vec::new();
    if let Some(hj) = hours_json {
        if let Ok(hv) = serde_json::from_str::<Value>(hj) {
            if let Some(list) = hv["hours"].as_array() {
                for h in list {
                    let Some((date, m)) = moment(&h["forecastTime"]) else { continue };
                    let Some(htemp) = amap_num(&h["temperature"], &["value"]) else { continue };
                    let rain = amap_num(&h["precipitation"], &["probability"]).map(qw_percent).unwrap_or(0.0);
                    let htext = amap_str(&h["condition"], "text");
                    let hcode = amap_str(&h["condition"], "code");
                    hours.push(Hour {
                        date,
                        hour: (m / 60) as u8,
                        temp: htemp,
                        sky: qweather_sky(hcode, htext),
                        rain,
                        light: is_day_on(date, m),
                    });
                }
            } else if amap_str(&hv, "code") == "200" {
                for h in hv["hourly"].as_array().into_iter().flatten() {
                    let Some((date, m)) = moment(&h["fxTime"]) else { continue };
                    let Some(htemp) = amap_num(h, &["temp"]) else { continue };
                    let rain = amap_num(h, &["pop"]).unwrap_or(0.0);
                    let htext = amap_str(h, "text");
                    hours.push(Hour {
                        date,
                        hour: (m / 60) as u8,
                        temp: htemp,
                        sky: qweather_sky(amap_str(h, "icon"), htext),
                        rain,
                        light: is_day_on(date, m),
                    });
                }
            }
        }
    }

    let air_text = air_json.and_then(qweather_air);
    let sky = qweather_sky(&icon, &text);

    Ok(Weather {
        at,
        temp,
        feels,
        wind,
        wind_text: None,
        weather_text: (!text.is_empty()).then_some(text),
        humidity,
        sky,
        day: is_day_on(at.0, at.1),
        air: None,
        air_text,
        hours,
        days,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hour {
    pub date: Date,
    pub hour: u8,
    pub temp: f32,
    pub sky: Sky,
    /// How likely rain is, in percent.
    pub rain: f32,
    pub light: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Day {
    pub date: Date,
    pub low: f32,
    pub high: f32,
    pub sky: Sky,
    pub rain: f32,
    pub uv: Option<f32>,
    /// Sunrise and sunset, in minutes. Near the poles there may be none.
    pub sun: Option<(i64, i64)>,
    /// Short weather description (used by Amap forecasts).
    pub desc: Option<String>,
}
/// All times are those of the town.
#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    /// When this was so.
    pub at: (Date, i64),
    pub temp: f32,
    pub feels: Option<f32>,
    pub wind: f32,
    /// Human-readable wind string (used by Amap, e.g. `"东南风 ≤3级"`).
    pub wind_text: Option<String>,
    /// Live weather description text (used by Amap, e.g. `"小雨"`).
    pub weather_text: Option<String>,
    pub humidity: f32,
    pub sky: Sky,
    pub day: bool,
    /// The European index and the American one, if they were asked for.
    pub air: Option<[f32; 2]>,
    /// Pre-formatted air quality text + warning flag (used by QWeather, e.g. `("46 优", false)`).
    pub air_text: Option<(String, bool)>,
    pub hours: Vec<Hour>,
    pub days: Vec<Day>,
}
impl Weather {
    /// Seven hours of a day: of today the next ones, every other one.
    pub fn hours(&self, day: usize) -> Vec<&Hour> {
        let now = (self.at.0, (self.at.1 / 60) as u8);
        match self.days.get(day) {
            Some(d) if d.date > now.0 => {
                let list: Vec<_> = self.hours.iter().filter(|h| h.date == d.date && h.hour > 0 && h.hour % 3 == 0).collect();
                if !list.is_empty() {
                    return list;
                }
                self.hours.iter().filter(|h| (h.date, h.hour) >= now && h.hour % 2 == now.1 % 2).take(7).collect()
            }
            // Every second hour by the clock, also when one of those between is missing.
            _ => self.hours.iter().filter(|h| (h.date, h.hour) >= now && h.hour % 2 == now.1 % 2).take(7).collect(),
        }
    }
    /// What the sun does next, and when: whether it rises.
    pub fn sun(&self) -> Option<(bool, i64)> {
        let mut days = self.days.iter().skip_while(|d| d.date < self.at.0);
        let (rise, set) = days.next()?.sun?;
        match self.at.1 {
            now if now < rise => Some((true, rise)),
            now if now < set => Some((false, set)),
            _ => Some((true, days.next()?.sun?.0)),
        }
    }
}

/// `2026-12-24T11:15`
fn moment(v: &Value) -> Option<(Date, i64)> {
    let (day, time) = v.as_str()?.split_once('T')?;
    let (h, m) = time.split_once(':')?;
    let (h, m): (i64, i64) = (h.parse().ok()?, m.get(..2)?.parse().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some((Date::parse(day)?, h * 60 + m))
}

pub fn weather(json: &str) -> Option<Weather> {
    let v: Value = serde_json::from_str(json).ok()?;
    let c = v.get("current")?;
    let f = |x: &Value| x.as_f64().unwrap_or(0.0) as f32;
    let (h, d) = (&v["hourly"], &v["daily"]);
    let hour = |(i, t): (usize, &Value)| {
        let (date, m) = moment(t)?;
        let (sky, light) = (sky(h["weather_code"][i].as_i64()?), h["is_day"][i].as_i64() != Some(0));
        // Without a temperature it would show 0°, which looks like frost.
        let temp = h["temperature_2m"][i].as_f64()? as f32;
        Some(Hour { date, hour: (m / 60) as u8, temp, sky, rain: f(&h["precipitation_probability"][i]), light })
    };
    let day = |(i, t): (usize, &Value)| {
        let date = Date::parse(t.as_str()?)?;
        let sun = |k: &str| moment(&d[k][i]).filter(|s| s.0 == date).map(|s| s.1);
        Some(Day {
            date,
            low: f(&d["temperature_2m_min"][i]),
            high: f(&d["temperature_2m_max"][i]),
            sky: sky(d["weather_code"][i].as_i64()?),
            rain: f(&d["precipitation_probability_max"][i]),
            uv: d["uv_index_max"][i].as_f64().map(|x| x as f32),
            sun: sun("sunrise").zip(sun("sunset")).filter(|(rise, set)| rise < set),
            desc: None,
        })
    };
    Some(Weather {
        at: moment(&c["time"])?,
        temp: c["temperature_2m"].as_f64()? as f32,
        feels: Some(c["apparent_temperature"].as_f64()? as f32),
        wind: c["wind_speed_10m"].as_f64()? as f32,
        wind_text: None,
        weather_text: None,
        humidity: c["relative_humidity_2m"].as_f64()? as f32,
        sky: sky(c["weather_code"].as_i64()?),
        day: c["is_day"].as_i64() != Some(0),
        air: None,
        air_text: None,
        hours: h["time"].as_array()?.iter().enumerate().filter_map(hour).collect(),
        days: d["time"].as_array()?.iter().enumerate().filter_map(day).collect(),
    })
}

/// How clean the air is, by the European index and by the American one.
pub fn air(json: &str) -> Option<[f32; 2]> {
    let v: Value = serde_json::from_str(json).ok()?;
    let f = |k: &str| Some(v["current"][k].as_f64()? as f32);
    Some([f("european_aqi")?, f("us_aqi")?])
}
/// From 0, good, to 3, very poor.
pub fn air_level(index: f32, american: bool) -> usize {
    let steps = if american { [50.0, 100.0, 150.0] } else { [40.0, 60.0, 80.0] };
    steps.iter().filter(|s| index > **s).count()
}

/// The address to fetch a calendar from. `webcal` is what links call it that are meant for a calendar program.
pub fn calendar(typed: &str) -> Option<String> {
    let (scheme, rest) = typed.trim().split_once("://")?;
    let secure = ["https", "webcal", "webcals"].iter().any(|s| scheme.eq_ignore_ascii_case(s));
    (secure && !rest.is_empty()).then(|| format!("https://{rest}"))
}

/// A local calendar file, such as one exported from Outlook or Apple Calendar, as an absolute path.
/// `file:///…` links and paths in quotes copied from Explorer are accepted too.
pub fn calendar_file(typed: &str) -> Option<String> {
    let raw = typed.trim().trim_matches('"');
    let there = |path: &str| {
        let path = Path::new(path);
        let ics = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ics"));
        (ics && path.is_file()).then(|| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().into_owned())
    };
    match raw.strip_prefix("file:///") {
        // A browser writes a space as `%20`. Who types the link may not, and names can have a `%` of their own.
        Some(path) => there(&crate::toast::decode(path)).or_else(|| there(path)),
        None => there(raw),
    }
}

/// A username, @mention or pasted GitHub profile address.
pub fn github_user(text: &str) -> &str {
    let path = text.split_once(['?', '#']).map_or(text, |(path, _)| path);
    path.trim_end_matches('/').rsplit(['/', '@']).next().unwrap_or("")
}

/// The public contributions calendar of a GitHub profile: `(date, level 0-4, count)`, oldest first.
pub fn contributions(html: &str) -> Vec<(Date, u8, u32)> {
    let attr = |tag: &str, k: &str| -> Option<String> {
        let s = tag.find(&format!("{k}=\""))? + k.len() + 2;
        Some(tag[s..].split('"').next()?.to_string())
    };
    let mut counts = std::collections::HashMap::new();
    for t in html.split("<tool-tip").skip(1) {
        let (Some(id), Some(text)) = (attr(t.split('>').next().unwrap_or(""), "for"), t.split('>').nth(1)) else { continue };
        let n = text.trim_start().split(' ').next().unwrap_or("").replace(',', "").parse::<u32>().unwrap_or(0);
        counts.insert(id, n);
    }
    let mut out: Vec<_> = html
        .split("<td")
        .skip(1)
        .filter_map(|t| {
            let tag = t.split('>').next()?;
            let date = Date::parse(&attr(tag, "data-date")?)?;
            let n = attr(tag, "id").and_then(|id| counts.get(&id).copied()).unwrap_or(0);
            Some((date, attr(tag, "data-level")?.parse().ok()?, n))
        })
        .collect();
    out.sort();
    out
}

/// `"key" "value"` pairs anywhere in a Valve KeyValues file. Quotes and backslashes in them come with a backslash.
pub fn vdf(text: &str, key: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let mut rest = l.chars();
            // The next thing in quotes, as it was meant.
            let mut quoted = || {
                rest.find(|c| *c == '"')?;
                let mut s = String::new();
                loop {
                    match rest.next()? {
                        '"' => return Some(s),
                        '\\' => match rest.next()? {
                            c @ ('"' | '\\') => s.push(c),
                            c => s.extend(['\\', c]),
                        },
                        c => s.push(c),
                    }
                }
            };
            let k = quoted()?;
            let v = quoted()?;
            k.eq_ignore_ascii_case(key).then_some(v)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_addresses() {
        for t in ["https://a.example/B.ics?k=C", "webcal://a.example/B.ics?k=C", "webcals://a.example/B.ics?k=C", "Webcal://a.example/B.ics?k=C", " HTTPS://a.example/B.ics?k=C "] {
            assert_eq!(calendar(t).as_deref(), Some("https://a.example/B.ics?k=C"), "{t}");
        }
        assert_eq!(calendar("https://a.example/?next=webcal://b").as_deref(), Some("https://a.example/?next=webcal://b"));
        for t in ["", "http://a.example/b.ics", "a.example/b.ics", "https://", "webcal:// ", "ftp://a.example"] {
            assert_eq!(calendar(t), None, "{t}");
        }
    }
    #[test]
    fn reads_local_calendar_files() {
        let path = std::env::temp_dir().join(format!("smooth-calendar-{}.ics", std::process::id()));
        std::fs::write(&path, "BEGIN:VCALENDAR\nEND:VCALENDAR\n").unwrap();
        let text = path.to_str().unwrap();
        let absolute = std::path::absolute(&path).unwrap();
        assert_eq!(calendar_file(text).as_deref(), absolute.to_str());
        assert_eq!(calendar_file(&format!("\"{text}\"")).as_deref(), absolute.to_str());
        assert_eq!(calendar_file(&format!("file:///{}", text.replace('\\', "/"))).as_deref(), absolute.to_str());
        assert_eq!(calendar_file("https://a.example/B.ics"), None);
        assert_eq!(calendar_file("missing.ics"), None);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn links_to_calendar_files_may_be_escaped() {
        let dir = std::env::temp_dir().join(format!("smooth-calendar-links-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let link = |name: &str| format!("file:///{}/{name}", dir.to_str().unwrap().replace('\\', "/"));
        for (name, written) in [("Đà Nẵng #100%.ics", "%C4%90%C3%A0%20N%E1%BA%B5ng%20%23100%25.ics"), ("Work #1.ics", "Work #1.ics"), ("100%.ics", "100%.ics"), ("a%20b.ics", "a%20b.ics")] {
            std::fs::write(dir.join(name), "").unwrap();
            assert_eq!(calendar_file(&link(written)).map(std::path::PathBuf::from), Some(dir.join(name)), "{written}");
        }
        // Where both are there, the link means what it says.
        std::fs::write(dir.join("a b.ics"), "").unwrap();
        assert_eq!(calendar_file(&link("a%20b.ics")).map(std::path::PathBuf::from), Some(dir.join("a b.ics")));
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn picks_a_london() {
        let t = towns(
            r#"{"results":[{"name":"London","admin1":"England","country":"United Kingdom","latitude":51.5,"longitude":-0.1},{"name":"London","admin1":"Ontario","country":"Canada","latitude":42.9,"longitude":-81.2}]}"#,
            "London",
        );
        assert_eq!(t[1].region, "Ontario, Canada");
        assert!(towns("{}", "").is_empty() && towns("x", "").is_empty());
    }
    #[test]
    fn a_larger_town_comes_before_a_county_seat() {
        let town = |name: &str, state: &str, kind: &str, n: u32| format!(r#"{{"name":"{name}","admin1":"{state}","feature_code":"{kind}","population":{n},"latitude":1.0,"longitude":1.0}}"#);
        let all = [town("Auburn Dam", "California", "DAM", 0), town("Auburn", "Nebraska", "PPLA2", 3500), town("New Auburn", "Ohio", "PPL", 90000), town("Auburn", "Washington", "PPL", 87000)];
        let json = format!(r#"{{"results":[{}]}}"#, all.join(","));
        let found: Vec<_> = towns(&json, "auburn, us").into_iter().map(|t| t.region).collect();
        assert_eq!(found, ["Washington", "Nebraska", "Ohio", "California"]);
    }
    #[test]
    fn a_state_gets_its_comma() {
        assert_eq!(town_names(" Auburn  Washington "), ["Auburn Washington", "Auburn, Washington"]);
        assert_eq!(town_names("Boston New Hampshire"), ["Boston New Hampshire", "Boston New, Hampshire", "Boston, New Hampshire"]);
        assert_eq!(town_names("Auburn, WA"), ["Auburn, WA"]);
        assert_eq!(town_names("London"), ["London"]);
    }
    #[test]
    fn reads_weather() {
        let w = weather(
            r#"{"current":{"time":"2026-12-24T11:15","temperature_2m":5.1,"apparent_temperature":2.0,"wind_speed_10m":9,"relative_humidity_2m":80,"weather_code":61,"is_day":1},
          "hourly":{"time":["2026-12-24T10:00","2026-12-24T11:00","2026-12-24T12:00"],"temperature_2m":[4,5,6],"weather_code":[3,61,0],"precipitation_probability":[1,2,3]},
          "daily":{"time":["2026-12-24"],"temperature_2m_min":[1],"temperature_2m_max":[7],"weather_code":[95]}}"#,
        )
        .unwrap();
        assert_eq!((w.sky, w.hours(0)[0].hour, w.days[0].sky, w.sun()), (Sky::Rain, 11, Sky::Storm, None));
        assert!(weather("{}").is_none());
    }
    #[test]
    fn an_hour_without_a_temperature_is_left_out() {
        let data = r#"{"current":{"time":"2026-12-24T10:00","temperature_2m":0,"apparent_temperature":0,"wind_speed_10m":9,"relative_humidity_2m":80,"weather_code":61,"is_day":1},
          "hourly":{"time":["2026-12-24T10:00","2026-12-24T11:00","2026-12-24T12:00","2026-12-24T13:00"],"temperature_2m":[0,null,6],"weather_code":[3,61,0,3],"precipitation_probability":[1,2,3,4]},
          "daily":{"time":["2026-12-24"],"temperature_2m_min":[0],"temperature_2m_max":[7],"weather_code":[95]}}"#;
        let w = weather(data).unwrap();
        assert_eq!(w.hours.iter().map(|h| (h.hour, h.temp, h.rain)).collect::<Vec<_>>(), [(10, 0.0, 1.0), (12, 6.0, 3.0)]);
        assert_eq!(w.hours(0).iter().map(|h| h.hour).collect::<Vec<_>>(), [10, 12]);
    }
    fn week() -> Weather {
        let days: Vec<Date> = (24..31).map(|d| Date::new(2026, 12, d)).collect();
        let hours: Vec<String> = days.iter().flat_map(|d| (0..24).map(move |h| format!("{}T{h:02}:00", d.key()))).collect();
        let sun = |t: &str| days.iter().map(|d| format!("{}T{t}", d.key())).collect::<Vec<_>>();
        let data = serde_json::json!({
            "current": {"time": "2026-12-24T11:15", "weather_code": 0, "temperature_2m": 0, "apparent_temperature": 0, "wind_speed_10m": 0, "relative_humidity_2m": 80},
            "hourly": {"time": hours, "temperature_2m": vec![0; hours.len()], "weather_code": vec![0; hours.len()], "is_day": (0..hours.len()).map(|h| (8..16).contains(&(h % 24)) as u8).collect::<Vec<_>>()},
            "daily": {"time": days.iter().map(|d| d.key()).collect::<Vec<_>>(), "weather_code": vec![0; 7], "sunrise": sun("07:40"), "sunset": sun("15:29"), "uv_index_max": vec![0.4; 7]}
        });
        weather(&data.to_string()).unwrap()
    }
    #[test]
    fn every_day_has_its_hours() {
        let w = week();
        let of = |n| w.hours(n).iter().map(|h| (h.date.d, h.hour)).collect::<Vec<_>>();
        assert_eq!(of(0), [(24, 11), (24, 13), (24, 15), (24, 17), (24, 19), (24, 21), (24, 23)]);
        assert_eq!(of(6), [(30, 3), (30, 6), (30, 9), (30, 12), (30, 15), (30, 18), (30, 21)]);
        assert!(w.hours(0)[0].light && !w.hours(0)[3].light);
    }
    #[test]
    fn the_sun_rises_and_sets() {
        let mut w = week();
        assert_eq!(w.sun(), Some((false, 15 * 60 + 29)));
        w.at.1 = 60;
        assert_eq!(w.sun(), Some((true, 7 * 60 + 40)));
        w.at.1 = 23 * 60;
        assert_eq!(w.sun(), Some((true, 7 * 60 + 40)));
        w.days[1].sun = None;
        assert_eq!(w.sun(), None, "a night without an end");
    }
    #[test]
    fn air_by_two_indexes() {
        assert_eq!(air(r#"{"current":{"european_aqi":44,"us_aqi":63}}"#), Some([44.0, 63.0]));
        assert_eq!(air(r#"{"current":{"european_aqi":null,"us_aqi":63}}"#), None);
        assert_eq!([12.0, 44.0, 77.0, 130.0].map(|v| air_level(v, false)), [0, 1, 2, 3]);
        assert_eq!([12.0, 44.0, 77.0, 130.0].map(|v| air_level(v, true)), [0, 0, 1, 2]);
    }
    #[test]
    fn a_missing_observation_is_not_a_zero_reading() {
        let mut data = serde_json::json!({
            "current": {"time": "2026-12-24T11:15", "weather_code": 0, "temperature_2m": 0, "apparent_temperature": 0, "wind_speed_10m": 0, "relative_humidity_2m": 80},
            "hourly": {"time": []},
            "daily": {"time": []}
        });
        assert_eq!(weather(&data.to_string()).unwrap().temp, 0.0);
        for field in ["temperature_2m", "apparent_temperature", "wind_speed_10m", "relative_humidity_2m"] {
            let old = data["current"][field].take();
            assert!(weather(&data.to_string()).is_none(), "{field}");
            data["current"][field] = old;
        }
    }
    #[test]
    fn reads_github_user() {
        for input in ["ada", "@ada", "https://github.com/ada/", "https://github.com/ada?tab=repositories", "https://github.com/ada/#readme", "https://github.com/ada?tab=repositories&q=org/repo"] {
            assert_eq!(github_user(input), "ada", "{input}");
        }
    }
    #[test]
    fn reads_contributions() {
        let h = r#"<td data-date="2026-12-24" id="d-0-1" data-level="3" role="x"></td><td data-date="2026-12-23" id="d-0-0" data-level="0"></td>
          <tool-tip id="t1" for="d-0-1" x>13 contributions on December 24th.</tool-tip><tool-tip for="d-0-0">No contributions on December 23rd.</tool-tip>"#;
        assert_eq!(contributions(h), [(Date::new(2026, 12, 23), 0, 0), (Date::new(2026, 12, 24), 3, 13)]);
    }
    #[test]
    fn steam_names_may_have_quotes() {
        assert_eq!(vdf(r#""name" "The \"Best\" Game""#, "name"), [r#"The "Best" Game"#]);
        assert_eq!(vdf(r#""path" "D:\\Games""#, "path"), [r"D:\Games"]);
    }
    #[test]
    fn reads_steam() {
        assert_eq!(vdf("\"AppState\"\n{\n\t\"appid\"\t\t\"322170\"\n\t\"name\"\t\t\"Geometry Dash\"\n}", "name"), ["Geometry Dash"]);
    }
    #[test]
    fn parses_amap_weather_and_districts() {
        assert_eq!(amap_sky("晴"), Sky::Clear);
        assert_eq!(amap_sky("晴间多云"), Sky::Partly);
        assert_eq!(amap_sky("多云"), Sky::Cloudy);
        assert_eq!(amap_sky("小雨"), Sky::Rain);
        assert_eq!(amap_sky("雷阵雨"), Sky::Storm);
        assert_eq!(amap_sky("大雪"), Sky::Snow);
        assert_eq!(amap_sky("雾霾"), Sky::Fog);

        let dist = r#"{"status":"1","info":"OK","districts":[{"adcode":"440300","name":"深圳市","center":"114.085947,22.547","level":"city","districts":[{"adcode":"440303","name":"罗湖区","center":"114.131663,22.548363","level":"district","districts":[]}]}]}"#;
        let found = amap_towns(dist).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].name.as_str(), found[0].adcode.as_str()), ("深圳市", "440300"));
        assert_eq!((found[1].name.as_str(), found[1].adcode.as_str(), found[1].region.as_str()), ("罗湖区", "440303", "深圳市 · 440303"));
        assert!(amap_towns(r#"{"status":"0","info":"INVALID_USER_KEY"}"#).is_err());

        let regeo = r#"{"status":"1","info":"OK","regeocode":{"addressComponent":{"province":"北京市","city":[],"district":"朝阳区","adcode":"110105"}}}"#;
        let here = amap_regeo(regeo, 39.9, 116.4).unwrap().unwrap();
        assert_eq!((here.name.as_str(), here.adcode.as_str(), here.region.as_str()), ("朝阳区", "110105", "北京市 · 110105"));

        let base = r#"{"status":"1","info":"OK","lives":[{"province":"广东","city":"罗湖区","adcode":"440303","weather":"小雨","temperature":"16","winddirection":"东南","windpower":"≤3","humidity":"85","reporttime":"2026-12-31 09:30:00"}]}"#;
        let all = r#"{"status":"1","info":"OK","forecasts":[{"city":"罗湖区","adcode":"440303","casts":[{"date":"2026-12-31","dayweather":"小雨","nightweather":"多云","daytemp":"20","nighttemp":"13"},{"date":"2027-01-01","dayweather":"晴","nightweather":"晴","daytemp":"22","nighttemp":"11"}]}]}"#;
        let w = amap_weather(base, Some(all)).unwrap();
        assert_eq!((w.temp, w.humidity, w.sky, w.day), (16.0, 85.0, Sky::Rain, true));
        assert_eq!(w.wind_text.as_deref(), Some("东南风 ≤3级"));
        assert_eq!(w.weather_text.as_deref(), Some("小雨"));
        assert_eq!(w.days.len(), 2);
        assert_eq!((w.days[0].low, w.days[0].high, w.days[0].desc.as_deref()), (13.0, 20.0, Some("小雨")));
        assert_eq!((w.days[1].sky, w.days[1].low, w.days[1].high), (Sky::Clear, 11.0, 22.0));
        assert!(amap_weather(r#"{"status":"0","info":"INVALID_USER_KEY"}"#, None).is_err());
    }
    #[test]
    fn parses_qweather_cities_and_full_forecast() {
        assert_eq!(qweather_sky("100", "晴"), Sky::Clear);
        assert_eq!(qweather_sky("101", "多云"), Sky::Partly);
        assert_eq!(qweather_sky("104", "阴"), Sky::Cloudy);
        assert_eq!(qweather_sky("302", "雷阵雨"), Sky::Storm);
        assert_eq!(qweather_sky("305", "小雨"), Sky::Rain);
        assert_eq!(qweather_sky("400", "小雪"), Sky::Snow);
        assert_eq!(qweather_sky("502", "霾"), Sky::Fog);

        let geo = r#"{"code":"200","location":[{"name":"罗湖","id":"101280603","lat":"22.55","lon":"114.13","adm2":"深圳","adm1":"广东省","country":"中国"}]}"#;
        let list = qweather_towns(geo).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].name.as_str(), list[0].qweather_id.as_str(), list[0].region.as_str()), ("罗湖", "101280603", "广东省 · 深圳"));

        let v1_cur = r#"{"validTime":"2026-12-31T13:30+08:00","condition":{"text":"阴","code":"104"},"temperature":{"value":20.27,"unit":"°C"},"feelsLike":{"value":20.65,"unit":"°C"},"humidity":0.69,"wind":{"speed":{"value":1.53,"unit":"m/s"}},"uvIndex":1}"#;
        let v1_hours = r#"{"hours":[{"forecastTime":"2026-12-31T14:00+08:00","condition":{"text":"小雨","code":"305"},"temperature":{"value":20.5,"unit":"°C"},"precipitation":{"probability":0.6}},{"forecastTime":"2026-12-31T15:00+08:00","condition":{"text":"多云","code":"101"},"temperature":{"value":21.0,"unit":"°C"},"precipitation":{"probability":0.2}}]}"#;
        let v1_days = r#"{"days":[{"forecastStartTime":"2026-12-31T00:00+08:00","astro":{"sunrise":"2026-12-31T06:59+08:00","sunset":"2026-12-31T17:40+08:00"},"temperatureMax":{"value":20.27,"unit":"°C"},"temperatureMin":{"value":14.03,"unit":"°C"},"uvIndexMax":2,"daytime":{"condition":{"text":"阴","code":"104"},"precipitation":{"probability":0.08}},"nighttime":{"condition":{"text":"小雨","code":"305"},"precipitation":{"probability":0.35}}}]}"#;
        let air = r#"{"indexes":[{"code":"cn-mee","aqi":70,"level":"2","category":"良"}]}"#;
        let w = qweather_weather(v1_cur, Some(v1_hours), Some(v1_days), Some(air)).unwrap();
        assert!((w.temp - 20.27).abs() < 0.01 && (w.feels.unwrap() - 20.65).abs() < 0.01);
        assert!((w.wind - 1.53 * 3.6).abs() < 0.05 && (w.humidity - 69.0).abs() < 0.1);
        assert_eq!((w.sky, w.day, w.weather_text.as_deref()), (Sky::Cloudy, true, Some("阴")));
        assert_eq!(w.air_text, Some(("70 良".into(), false)));
        assert_eq!(w.hours.len(), 2);
        assert_eq!((w.hours[0].hour, w.hours[0].sky, w.hours[0].rain.round() as i32), (14, Sky::Rain, 60));
        assert_eq!(w.days.len(), 1);
        assert_eq!((w.days[0].low.round() as i32, w.days[0].high.round() as i32, w.days[0].rain.round() as i32, w.days[0].uv, w.days[0].sun), (14, 20, 35, Some(2.0), Some((6 * 60 + 59, 17 * 60 + 40))));
        assert!(qweather_weather(r#"{"error":{"status":403,"title":"Deprecated","detail":"This API has been deprecated"}}"#, None, None, None).is_err());

        // Legacy v7 payload still parses cleanly.
        let now = r#"{"code":"200","now":{"obsTime":"2026-12-31T10:30+08:00","temp":"21","feelsLike":"20","icon":"305","text":"小雨","windSpeed":"8","humidity":"82"}}"#;
        let h24 = r#"{"code":"200","hourly":[{"fxTime":"2026-12-31T11:00+08:00","temp":"22","icon":"305","text":"小雨","pop":"60"},{"fxTime":"2026-12-31T12:00+08:00","temp":"23","icon":"101","text":"多云","pop":"20"}]}"#;
        let d7 = r#"{"code":"200","daily":[{"fxDate":"2026-12-31","sunrise":"07:03","sunset":"17:48","tempMax":"23","tempMin":"15","iconDay":"305","textDay":"小雨","uvIndex":"3"}]}"#;
        let w7 = qweather_weather(now, Some(h24), Some(d7), Some(air)).unwrap();
        assert_eq!((w7.temp, w7.feels, w7.wind, w7.humidity, w7.sky, w7.day), (21.0, Some(20.0), 8.0, 82.0, Sky::Rain, true));
        assert!(qweather_weather(r#"{"code":"401"}"#, None, None, None).is_err());
    }
}
