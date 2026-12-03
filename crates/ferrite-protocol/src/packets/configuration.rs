use crate::{Bound, Decode, DecodeError, Encode, Packet, RestBytes, State, VarInt};
macro_rules! fields {
    ($name:ident {$($field:ident: $ty:ty),* $(,)?}) => {
        #[derive(Debug, Clone, PartialEq)] pub struct $name { $(pub $field: $ty),* }
        impl Encode for $name { fn encode(&self, out: &mut Vec<u8>) { $(self.$field.encode(out);)* } }
        impl Decode for $name { fn decode(buf: &mut &[u8]) -> Result<Self, DecodeError> { Ok(Self { $($field: <$ty>::decode(buf)?),* }) } }
    }
}
macro_rules! packet { ($name:ident, $id:expr, $bound:ident, {$($field:ident: $ty:ty),* $(,)?}) => {
    fields!($name {$($field: $ty),*}); impl Packet for $name { const ID:i32=$id; const STATE:State=State::Configuration; const BOUND:Bound=Bound::$bound; }
}; }
fields!(KnownPack {
    namespace: String,
    id: String,
    version: String
});
fields!(Tag {name: String, entries: Vec<VarInt>});
fields!(RegistryTags {registry: String, tags: Vec<Tag>});
packet!(ClientboundKnownPacks, 15, Clientbound, {packs: Vec<KnownPack>});
packet!(ServerboundKnownPacks, 7, Serverbound, {packs: Vec<KnownPack>});
packet!(UpdateTags, 14, Clientbound, {registries: Vec<RegistryTags>});
packet!(ClientboundCustomPayload, 1, Clientbound, {channel: String, data: RestBytes});
packet!(ServerboundCustomPayload, 2, Serverbound, {channel: String, data: RestBytes});
packet!(ClientboundKeepAlive, 4, Clientbound, {id: i64});
packet!(ServerboundKeepAlive, 4, Serverbound, {id: i64});
/// `RegistryData`: a registry's entry ids, each optionally with its data as a nameless network
/// NBT tag (no data means the client uses the entry from a known pack).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RegistryData {
    pub registry: String,
    pub entries: Vec<String>,
    /// Data of `entries[i]` when `Some`; entries past the end of this list have none.
    pub entry_data: Vec<Option<ferrite_nbt::Tag>>,
}
impl Encode for RegistryData {
    fn encode(&self, out: &mut Vec<u8>) {
        self.registry.encode(out);
        VarInt(self.entries.len() as i32).encode(out);
        for (index, e) in self.entries.iter().enumerate() {
            e.encode(out);
            match self.entry_data.get(index).and_then(Option::as_ref) {
                Some(tag) => {
                    true.encode(out);
                    out.extend(
                        ferrite_nbt::binary::write_network(tag)
                            .expect("registry entry NBT is encodable"),
                    );
                }
                None => false.encode(out),
            }
        }
    }
}
impl Decode for RegistryData {
    fn decode(buf: &mut &[u8]) -> Result<Self, DecodeError> {
        let registry = String::decode(buf)?;
        let n = usize::try_from(VarInt::decode(buf)?.0)
            .map_err(|_| DecodeError::Invalid("registry length"))?;
        if n > buf.len() {
            return Err(DecodeError::Invalid("registry length"));
        }
        let mut entries = Vec::with_capacity(n);
        let mut entry_data = Vec::with_capacity(n);
        for _ in 0..n {
            entries.push(String::decode(buf)?);
            if bool::decode(buf)? {
                let (tag, used) = ferrite_nbt::binary::read_network_prefix(buf)
                    .map_err(|_| DecodeError::Invalid("invalid registry entry NBT"))?;
                *buf = &buf[used..];
                entry_data.push(Some(tag));
            } else {
                entry_data.push(None);
            }
        }
        if entry_data.iter().all(Option::is_none) {
            entry_data.clear();
        }
        Ok(Self {
            registry,
            entries,
            entry_data,
        })
    }
}
impl Packet for RegistryData {
    const ID: i32 = 7;
    const STATE: State = State::Configuration;
    const BOUND: Bound = Bound::Clientbound;
}
macro_rules! empty {
    ($name:ident, $bound:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $name;
        impl Encode for $name {
            fn encode(&self, _: &mut Vec<u8>) {}
        }
        impl Decode for $name {
            fn decode(_: &mut &[u8]) -> Result<Self, DecodeError> {
                Ok(Self)
            }
        }
        impl Packet for $name {
            const ID: i32 = 3;
            const STATE: State = State::Configuration;
            const BOUND: Bound = Bound::$bound;
        }
    };
}
empty!(FinishConfiguration, Clientbound);
empty!(AcknowledgeFinishConfiguration, Serverbound);
packet!(ClientInformation, 0, Serverbound, {locale:String,view_distance:i8,chat_mode:VarInt,chat_colors:bool,skin_parts:u8,main_hand:VarInt,text_filtering:bool,server_listing:bool,particle_status:VarInt});
packet!(ConfigurationDisconnect, 2, Clientbound, {reason:crate::types::PlainText});
