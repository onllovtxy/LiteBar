use smooth_core::charge::list::{address, kind_of_appearance, kind_of_class};
use smooth_core::charge::Kind;
use windows::core::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Foundation::IPropertyValue;
use windows_collections::IIterable;

const CONNECTED: &HSTRING = h!("System.Devices.Aep.IsConnected");
const CLASS_MAJOR: &HSTRING = h!("System.Devices.Aep.Bluetooth.Cod.Major");
const CLASS_MINOR: &HSTRING = h!("System.Devices.Aep.Bluetooth.Cod.Minor");
const APPEARANCE: &HSTRING = h!("System.Devices.Aep.Bluetooth.Le.Appearance");
const BATTERY: &HSTRING = h!("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2");
const DRIVER_LEVEL: &HSTRING = h!("System.Devices.DeviceInstanceId:~<\"BTH\"");

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Paired {
    pub id: String,
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    pub kind: Kind,
    pub vendor: u16,
    pub product: u16,
}

struct Battery {
    name: String,
    instance: String,
    level: u8,
}

fn value(d: &DeviceInformation, key: &HSTRING) -> Option<IPropertyValue> {
    d.Properties().ok()?.Lookup(key).ok()?.cast().ok()
}
fn number(d: &DeviceInformation, key: &HSTRING) -> Option<u16> {
    value(d, key)?.GetUInt16().ok()
}

fn ask(selector: Result<HSTRING>) -> Result<Vec<Paired>> {
    let props: IIterable<HSTRING> = [CONNECTED, CLASS_MAJOR, CLASS_MINOR, APPEARANCE].map(HSTRING::clone).to_vec().into();
    let all = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector?, &props)?.join()?;
    Ok(all
        .into_iter()
        .filter_map(|d| {
            let by_class = kind_of_class(number(&d, CLASS_MAJOR).unwrap_or(0), number(&d, CLASS_MINOR).unwrap_or(0));
            let kind = if by_class == Kind::Other { kind_of_appearance(number(&d, APPEARANCE).unwrap_or(0)) } else { by_class };
            Some(Paired {
                id: d.Id().ok()?.to_string(),
                name: d.Name().ok()?.to_string(),
                connected: value(&d, CONNECTED).and_then(|v| v.GetBoolean().ok()).unwrap_or(false),
                kind,
                ..Paired::default()
            })
        })
        .collect())
}

fn batteries() -> Result<Vec<Battery>> {
    let props: IIterable<HSTRING> = vec![BATTERY.clone()].into();
    let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(DRIVER_LEVEL, &props, DeviceInformationKind::Device)?.join()?;
    Ok(all.into_iter().filter_map(|d| Some(Battery { level: value(&d, BATTERY)?.GetUInt8().ok()?, name: d.Name().ok()?.to_string(), instance: d.Id().ok()?.to_string() })).collect())
}

pub fn paired() -> Vec<Paired> {
    let mut out = ask(BluetoothDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default();
    for d in ask(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default() {
        match out.iter_mut().find(|o| o.name == d.name) {
            Some(o) => {
                o.connected |= d.connected;
                if o.kind == Kind::Other {
                    o.kind = d.kind;
                }
            }
            None => out.push(d),
        }
    }
    out.retain(|d| !d.name.is_empty());
    if out.iter().any(|d| d.connected) {
        for b in batteries().unwrap_or_default() {
            if let Some(d) = out.iter_mut().find(|d| d.connected && b.name.starts_with(&d.name)) {
                let a = address(&b.instance);
                (d.battery, d.vendor, d.product) = (Some(b.level.min(100)), a.vendor, a.product);
            }
        }
    }
    out
}
