//! Proxy graphics: the drawing a program left of an object of its own, which `ezdxf.proxygraphic` turns into entities.

use crate::doc::{BYLAYER, BoundaryPath, Data, Doc, Entity, Graphic, LINEWEIGHT_DEFAULT, Parts, Text, Vertex, key};
use crate::factory;
use crate::loader::{PAGE_NAMES, Tag, Value, decode_page};
use crate::math::{Matrix44, NULLVEC, PI, RAD2DEG, Vec2, Vec3, X_AXIS, Z_AXIS, isclose};
use crate::path::Ocs;
use crate::transform::{self, TransformError};

/// The bytes of all the tags of a binary group code, one after the other.
fn joined<'a>(tags: impl IntoIterator<Item = &'a Tag>) -> Vec<u8> {
    let mut out = Vec::new();
    for t in tags {
        if let Value::Binary(data) = &t.value {
            out.extend_from_slice(data);
        }
    }
    out
}

/// `DXFTagStorage.load_proxy_graphic`: the graphic of an entity ezdxf has no class for.
pub(crate) fn of_tag_storage(parts: &Parts) -> Vec<u8> {
    let found = parts.subclasses.iter().find(|s| s.first().is_some_and(|t| t.text() == "AcDbEntity"));
    found.map(|s| joined(s.iter().filter(|t| t.code == 310))).unwrap_or_default()
}

/// `DXFGraphic.load_dxf_attribs`: the graphic among the graphic attributes of an entity ezdxf has a class for; `None`
/// without any, for an empty one is one to it.
pub(crate) fn of_entity(parts: &Parts) -> Option<Vec<u8>> {
    let tags = parts.subclasses.get(usize::from(!parts.r12))?;
    tags.iter().any(|t| t.code == 310).then(|| joined(tags.iter().filter(|t| t.code == 310)))
}

/// `ACADProxyEntity.load_proxy_graphic`: after the length of the graphic in its own subclass, else as any entity.
pub(crate) fn of_proxy_entity(parts: &Parts) -> Vec<u8> {
    if let Some(tags) = parts.subclasses.get(2) {
        for length_code in [92, 160] {
            if let Some(at) = tags.iter().position(|t| t.code == length_code) {
                let data = joined(tags[at + 1..].iter().take_while(|t| t.code == 310));
                if !data.is_empty() {
                    return data;
                }
            }
        }
    }
    of_entity(parts).unwrap_or_default()
}

/// Why a graphic is not read on.
enum Stop {
    /// `struct.error`, which the traits of a mesh may raise.
    Struct(String),
    /// Any other exception.
    Other(String),
}

impl From<(String, String)> for Stop {
    fn from((_, message): (String, String)) -> Self {
        Self::Other(message)
    }
}

fn other(message: &str) -> Stop {
    Stop::Other(message.to_owned())
}

/// `struct.unpack` of one value.
fn unpack<const N: usize>(data: &[u8]) -> Result<[u8; N], Stop> {
    data.try_into().map_err(|_| Stop::Struct(format!("unpack requires a buffer of {N} bytes")))
}

/// `ByteStream`: values at places aligned to four bytes.
struct ByteStream<'a> {
    buffer: &'a [u8],
    index: usize,
}

const fn align(index: usize) -> usize {
    index.next_multiple_of(4)
}

impl<'a> ByteStream<'a> {
    const fn new(buffer: &'a [u8]) -> Self {
        Self { buffer, index: 0 }
    }

    /// `read_struct` of `N` bytes.
    fn read<const N: usize>(&mut self) -> Result<[u8; N], Stop> {
        let (index, size) = (self.index, self.buffer.len());
        if index >= size {
            return Err(other("Unexpected end of buffer."));
        }
        let Some(data) = self.buffer.get(index..index + N) else {
            return Err(Stop::Struct(format!(
                "unpack_from requires a buffer of at least {} bytes for unpacking {N} bytes at offset {index} (actual buffer \
                 size is {size})",
                index + N
            )));
        };
        self.index = align(index + N);
        Ok(data.try_into().unwrap_or([0; N]))
    }

    /// `read_struct("<{N / 8}d")`.
    fn floats<const N: usize>(&mut self) -> Result<Vec<f64>, Stop> {
        Ok(self.read::<N>()?.as_chunks::<8>().0.iter().map(|b| f64::from_le_bytes(*b)).collect())
    }

    /// `read_struct("<{N / 4}L")`.
    fn longs<const N: usize>(&mut self) -> Result<Vec<u32>, Stop> {
        Ok(self.read::<N>()?.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect())
    }

    fn float(&mut self) -> Result<f64, Stop> {
        self.read::<8>().map(f64::from_le_bytes)
    }

    fn long(&mut self) -> Result<u32, Stop> {
        self.read::<4>().map(u32::from_le_bytes)
    }

    fn signed_long(&mut self) -> Result<i32, Stop> {
        self.read::<4>().map(i32::from_le_bytes)
    }

    fn vertex(&mut self) -> Result<Vec3, Stop> {
        let v = self.floats::<24>()?;
        Ok(Vec3::new(v[0], v[1], v[2]))
    }

    /// `read_padded_string(encoding)`; none for bytes that are not of the encoding.
    fn padded_string(&mut self, page: &str) -> Result<Option<String>, Stop> {
        let rest = self.buffer.get(self.index..).unwrap_or_default();
        let Some(end) = rest.iter().position(|&b| b == 0) else {
            return Err(other("Unexpected end of buffer, did not detect terminating zero byte."));
        };
        self.index = align(self.index + end + 1);
        let text = decode_page(&rest[..end], page);
        Ok((!text.contains(char::REPLACEMENT_CHARACTER)).then_some(text))
    }

    /// `read_padded_unicode_string()`; none for bytes that are not UTF-16.
    fn padded_unicode_string(&mut self) -> Result<Option<String>, Stop> {
        let rest = self.buffer.get(self.index..).unwrap_or_default();
        let pairs = rest.as_chunks::<2>().0;
        let Some(end) = pairs.iter().position(|p| *p == [0, 0]) else {
            return Err(other("Unexpected end of buffer, did not detect terminating zero bytes."));
        };
        self.index = align(self.index + end * 2 + 2);
        let units: Vec<u16> = pairs[..end].iter().map(|p| u16::from_le_bytes(*p)).collect();
        Ok(String::from_utf16(&units).ok())
    }

    /// A text of either kind.
    fn string(&mut self, unicode: bool, page: &str) -> Result<Option<String>, Stop> {
        if unicode { self.padded_unicode_string() } else { self.padded_string(page) }
    }
}

/// `BitStream`: the packed values of a DWG file.
struct BitStream<'a> {
    buffer: &'a [u8],
    index: usize,
}

impl<'a> BitStream<'a> {
    const fn new(buffer: &'a [u8]) -> Self {
        Self { buffer, index: 0 }
    }

    fn bits(&mut self, count: usize) -> Result<u32, Stop> {
        let next = self.index + count;
        if (next - 1) >> 3 > self.buffer.len() {
            return Err(other("Unexpected end of buffer."));
        }
        let first = self.index;
        self.index = next;
        let mut value = 0;
        for at in first..next {
            let byte = self.buffer.get(at >> 3).ok_or_else(|| other("index out of bounds on dimension 1"))?;
            value = value << 1 | u32::from(byte & (0x80 >> (at & 7)) != 0);
        }
        Ok(value)
    }

    fn byte(&mut self) -> Result<u8, Stop> {
        self.bits(8).map(|v| v as u8)
    }

    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], Stop> {
        let mut out = [0; N];
        if self.index & 7 != 0 {
            for b in &mut out {
                *b = self.byte()?;
            }
            return Ok(out);
        }
        let start = self.index >> 3;
        let found = self.buffer.get(start..start + N).ok_or_else(|| other("Unexpected end of buffer."))?;
        out.copy_from_slice(found);
        self.index += N << 3;
        Ok(out)
    }

    fn float(&mut self) -> Result<f64, Stop> {
        self.bytes().map(f64::from_le_bytes)
    }

    fn bit_short(&mut self) -> Result<i32, Stop> {
        Ok(match self.bits(2)? {
            0 => i32::from(i16::from_le_bytes(self.bytes()?)),
            1 => i32::from(self.byte()?),
            2 => 0,
            _ => 256,
        })
    }

    fn bit_long(&mut self) -> Result<i32, Stop> {
        Ok(match self.bits(2)? {
            0 => i32::from_le_bytes(self.bytes()?),
            1 => i32::from(self.byte()?),
            2 => 0,
            _ => 256,
        })
    }

    fn bit_double(&mut self) -> Result<f64, Stop> {
        Ok(match self.bits(2)? {
            0 => self.float()?,
            1 => 1.0,
            _ => 0.0,
        })
    }

    fn bit_double_default(&mut self, default: f64) -> Result<f64, Stop> {
        let mut data = default.to_le_bytes();
        Ok(match self.bits(2)? {
            0 => default,
            1 => {
                for b in &mut data[..4] {
                    *b = self.byte()?;
                }
                f64::from_le_bytes(data)
            }
            2 => {
                for i in [4, 5, 0, 1, 2, 3] {
                    data[i] = self.byte()?;
                }
                f64::from_le_bytes(data)
            }
            _ => self.float()?,
        })
    }
}

/// `ProxyGraphic`: the attributes the graphic sets as it goes.
struct Reader {
    page: &'static str,
    r2010: bool,
    layers: Vec<String>,
    linetypes: Vec<String>,
    graphic: Graphic,
    fill: bool,
    matrices: Vec<Matrix44>,
}

/// The names of a table in its order, each once: a later entry takes the place of one of the same name.
fn names<'a>(entries: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in entries {
        let k = key(name);
        match out.iter_mut().find(|n| key(n) == k) {
            Some(old) => old.clone_from(name),
            None => out.push(name.clone()),
        }
    }
    out
}

/// The entities of a proxy graphic, and the message of the `ProxyGraphicError` that stops it after them.
#[must_use]
pub fn virtual_entities(doc: &Doc, data: &[u8]) -> (Vec<Entity>, Option<String>) {
    // `toencoding($DWGCODEPAGE)`
    let name = match doc.header.get("$DWGCODEPAGE") {
        Some(Value::Text(t)) => t.as_str(),
        _ => "ANSI_1252",
    };
    let mut reader = Reader {
        page: PAGE_NAMES.iter().find(|p| name.ends_with(**p)).copied().unwrap_or("1252"),
        r2010: doc.version.as_str() >= "AC1024",
        layers: names(doc.layers.iter().map(|l| &l.name)),
        linetypes: names(doc.linetypes.iter().map(|l| &l.name)),
        graphic: Graphic::default(),
        fill: false,
        matrices: Vec::new(),
    };
    let mut out = Vec::new();
    let error = match reader.read_all(data, &mut out) {
        Ok(()) => None,
        Err(Stop::Struct(message) | Stop::Other(message)) => Some(format!("Proxy graphic error: {message}")),
    };
    (out, error)
}

impl Reader {
    fn read_all(&mut self, data: &[u8], out: &mut Vec<Entity>) -> Result<(), Stop> {
        let mut index = 8;
        while index < data.len() {
            let Some(head) = data.get(index..index + 8) else {
                return Err(Stop::Struct(format!(
                    "unpack_from requires a buffer of at least {} bytes for unpacking 8 bytes at offset {index} (actual buffer \
                     size is {})",
                    index + 8,
                    data.len()
                )));
            };
            let size = u32::from_le_bytes(unpack(&head[..4])?) as usize;
            let kind = u32::from_le_bytes(unpack(&head[4..])?);
            if size < 8 {
                return Err(other("parsing error: chunk size < 8 bytes"));
            }
            let end = index + size;
            if let Some(mut entity) = self.read(kind, &data[index + 8..end.min(data.len())])? {
                if let Some(m) = self.matrices.last() {
                    transform::transform(&mut entity, m).map_err(|e| other(&transform_message(&entity, e)))?;
                }
                out.push(entity);
                // the filling is of one entity
                self.fill = false;
            }
            index = end;
        }
        Ok(())
    }

    /// The method of a kind of chunk.
    fn read(&mut self, kind: u32, data: &[u8]) -> Result<Option<Entity>, Stop> {
        let long = || unpack::<4>(data).map(u32::from_le_bytes);
        match kind {
            2 => self.circle(data).map(Some),
            3 => self.circle_3p(data).map(Some),
            4 => self.circular_arc(data).map(Some),
            5 => self.circular_arc_3p(data).map(Some),
            6 => {
                let vertices = load_vertices(data, false)?;
                self.polyline(&vertices, false)
            }
            7 => {
                let vertices = load_vertices(data, false)?;
                if self.fill { self.filled_polygon(&vertices).map(Some) } else { self.polyline(&vertices, true) }
            }
            8 => self.mesh(data),
            9 => self.shell(data),
            10 => self.text(data, false).map(Some),
            11 => self.text2(data, false).map(Some),
            12 => self.xline(data, "XLINE").map(Some),
            13 => self.xline(data, "RAY").map(Some),
            14 => {
                self.graphic.true_color = None;
                self.graphic.color = Some(i64::from(long()?)).filter(|c| *c < BYLAYER);
                Ok(None)
            }
            16 => {
                if let Some(name) = self.layers.get(long()? as usize) {
                    self.graphic.layer.clone_from(name);
                }
                Ok(None)
            }
            18 => {
                let index = long()?;
                self.graphic.linetype = match self.linetypes.get(index as usize + 2) {
                    Some(name) => Some(name.clone()),
                    None if index == 32766 => Some("BYBLOCK".to_owned()),
                    None => None,
                };
                Ok(None)
            }
            19 => long().map(|_| None),
            20 => {
                self.fill = long()? != 0;
                Ok(None)
            }
            22 => {
                (self.graphic.color, self.graphic.true_color) = (None, None);
                let raw = long()?;
                match raw >> 24 {
                    0xC0 => {}
                    0xC1 | 0xC8 => self.graphic.color = Some(0),
                    0xC2 => self.graphic.true_color = Some(i64::from(raw & 0x00FF_FFFF)),
                    0xC3 => self.graphic.color = Some(i64::from(raw & 0xFF)),
                    flags => return Err(Stop::Other(format!("Unknown color type: 0x{flags:02x}"))),
                }
                Ok(None)
            }
            23 => {
                let w = i64::from(long()?);
                let w = if w > 211 { (w - 0x1_0000_0000).max(LINEWEIGHT_DEFAULT) } else { w };
                self.graphic.lineweight = Some(w);
                Ok(None)
            }
            24 => {
                self.graphic.ltscale = Some(f64::from_le_bytes(unpack(data)?));
                Ok(None)
            }
            25 => unpack::<8>(data).map(|_| None),
            29 => {
                let values = unpack::<128>(data)?;
                let m: Vec<f64> = values.as_chunks::<8>().0.iter().map(|b| f64::from_le_bytes(*b)).collect();
                // `Matrix44(values).transpose()`
                let mut t = Matrix44::default();
                for (i, v) in m.iter().enumerate() {
                    t.m[i % 4 * 4 + i / 4] = *v;
                }
                self.matrices.push(t);
                Ok(None)
            }
            31 => {
                self.matrices.pop();
                Ok(None)
            }
            32 => {
                let vertices = load_vertices(data, true)?;
                self.polyline(&vertices, false)
            }
            33 => self.lwpolyline(data),
            36 => self.text(data, true).map(Some),
            38 => self.text2(data, true).map(Some),
            44 => self.elliptic_arc(data).map(Some),
            _ => Ok(None),
        }
    }

    /// `factory.new(kind, attribs)` with `_build_dxf_attribs()`: what is not at its default.
    fn new_entity(&self, kind: &str, data: Data) -> Result<Entity, Stop> {
        let mut g = self.graphic.clone();
        // the line weight starts as "default", which an entity without the attribute has as "by layer"
        g.lineweight = g.lineweight.filter(|w| *w != LINEWEIGHT_DEFAULT);
        g.linetype = g.linetype.filter(|n| n != "BYLAYER");
        g.ltscale = g.ltscale.filter(|s| *s != 1.0);
        Ok(factory::new(kind, &g, data)?)
    }

    fn circle(&self, data: &[u8]) -> Result<Entity, Stop> {
        let mut bs = ByteStream::new(data);
        let center = bs.vertex()?;
        let radius = bs.float()?;
        let normal = bs.vertex()?;
        let center = if normal.near(Z_AXIS) { center } else { ocs_of(normal)?.from_wcs(center) };
        self.new_entity("CIRCLE", Data::Circle { center, radius, extrusion: factory::extrusion(normal) })
    }

    fn circle_3p(&self, data: &[u8]) -> Result<Entity, Stop> {
        let mut bs = ByteStream::new(data);
        let (p1, p2, p3) = (bs.vertex()?, bs.vertex()?, bs.vertex()?);
        let (center, radius) = circle_from_3p(p1.vec2(), p2.vec2(), p3.vec2())?;
        self.new_entity("CIRCLE", Data::Circle { center: center.vec3(), radius, extrusion: Z_AXIS })
    }

    fn circular_arc(&self, data: &[u8]) -> Result<Entity, Stop> {
        let mut bs = ByteStream::new(data);
        let mut center = bs.vertex()?;
        let radius = bs.float()?;
        let normal = bs.vertex()?;
        let start = bs.vertex()?;
        let sweep = bs.float()?;
        let mut extrusion = Z_AXIS;
        let (start_angle, end_angle);
        if normal.near(Z_AXIS) {
            start_angle = start.angle_deg();
            end_angle = start_angle + sweep * RAD2DEG;
        } else {
            // `UCS(ux=start, uz=normal)`
            let unit = |v: Vec3| if v.magnitude() == 0.0 { Err(other("float division")) } else { Ok(v.normalize(1.0)) };
            let ucs = Matrix44::ucs(unit(start)?, unit(normal.cross(start))?, unit(normal)?, NULLVEC);
            let ocs = ocs_of(normal)?;
            start_angle = ocs.from_wcs(ucs.transform(X_AXIS)).angle_deg();
            end_angle = ocs.from_wcs(ucs.transform(Vec3::from_angle(sweep, 1.0))).angle_deg();
            extrusion = factory::extrusion(normal);
            center = ocs.from_wcs(center);
        }
        self.new_entity("ARC", Data::Arc { center, radius, start_angle, end_angle, extrusion })
    }

    fn circular_arc_3p(&self, data: &[u8]) -> Result<Entity, Stop> {
        let mut bs = ByteStream::new(data);
        let (p1, p2, p3) = (bs.vertex()?.vec2(), bs.vertex()?.vec2(), bs.vertex()?.vec2());
        // `ConstructionArc.from_3p(p1, p3, p2)`
        if p1 == p3 {
            return Err(other("Start- and end point have to be different points."));
        }
        if p2 == p1 || p2 == p3 {
            return Err(other("def_point has to be different to start- and end point"));
        }
        let (center, radius) = circle_from_3p(p1, p3, p2)?;
        let angle = |p: Vec2| (p - center).angle() * RAD2DEG;
        let data = Data::Arc { center: center.vec3(), radius, start_angle: angle(p1), end_angle: angle(p3), extrusion: Z_AXIS };
        self.new_entity("ARC", data)
    }

    fn elliptic_arc(&self, data: &[u8]) -> Result<Entity, Stop> {
        let mut bs = ByteStream::new(data);
        let center = bs.vertex()?;
        let extrusion = bs.vertex()?;
        let major = bs.float()?;
        let minor = bs.float()?;
        if major == 0.0 {
            return Err(other("float division by zero"));
        }
        let ratio = transform::clamp_axis_ratio(minor / major);
        let start_param = bs.float()?;
        let end_param = bs.float()?;
        let angle = bs.float()?;
        let major_axis = ocs_of(extrusion)?.to_wcs(Vec3::from_angle(angle, major));
        if major_axis.near(NULLVEC) {
            return Err(Stop::Other(
                "Invalid value (0.0, 0.0, 0.0) for attribute \"major_axis\" in entity ELLIPSE(#None).".to_owned(),
            ));
        }
        let extrusion = factory::extrusion(extrusion);
        self.new_entity("ELLIPSE", Data::Ellipse { center, major_axis, ratio, start_param, end_param, extrusion })
    }

    fn filled_polygon(&self, vertices: &[Vec3]) -> Result<Entity, Stop> {
        let elevation = vertices.first().map_or(0.0, |v| v.z);
        let path =
            BoundaryPath::Polyline { flags: 3, closed: true, vertices: vertices.iter().map(|v| (v.x, v.y, 0.0)).collect() };
        let hatch = factory::solid_hatch(elevation, Z_AXIS, path);
        self.new_entity("HATCH", Data::Hatch(hatch))
    }

    /// `_polyline(vertices, close)`: a POINT for one place; nothing for no vertices.
    fn polyline(&self, vertices: &[Vec3], close: bool) -> Result<Option<Entity>, Stop> {
        match vertices {
            [] => return Ok(None),
            [p] => return self.new_entity("POINT", Data::Point { location: *p, angle: 0.0, extrusion: Z_AXIS }).map(Some),
            [p, q] if p.near(*q) => {
                return self.new_entity("POINT", Data::Point { location: *p, angle: 0.0, extrusion: Z_AXIS }).map(Some);
            }
            _ => {}
        }
        let flat = vertices.iter().all(|v| isclose(vertices[0].z, v.z, 1e-9, 0.0));
        let flags = if flat { 0 } else { 8 } | i64::from(close);
        self.polyline_of(flags, vertices.iter().map(|v| vertex(*v, if flat { 0 } else { 32 })).collect(), 0, 0).map(Some)
    }

    fn polyline_of(&self, flags: i64, vertices: Vec<Vertex>, m_count: i64, n_count: i64) -> Result<Entity, Stop> {
        let data = Data::Polyline {
            flags,
            elevation: None,
            start_width: 0.0,
            end_width: 0.0,
            extrusion: Z_AXIS,
            vertices,
            m_count,
            n_count,
        };
        self.new_entity("POLYLINE", data)
    }

    fn lwpolyline(&self, data: &[u8]) -> Result<Option<Entity>, Stop> {
        let mut bs = BitStream::new(data);
        bs.bytes::<4>()?;
        let flag = bs.bit_short()?;
        let const_width = if flag & 4 != 0 { Some(bs.bit_double()?) } else { None };
        let elevation = if flag & 8 != 0 { bs.bit_double()? } else { 0.0 };
        if flag & 2 != 0 {
            bs.bit_double()?;
        }
        let extrusion = if flag & 1 != 0 { Vec3::new(bs.bit_double()?, bs.bit_double()?, bs.bit_double()?) } else { Z_AXIS };
        let count = bs.bit_long()?;
        if count <= 0 {
            return Ok(None);
        }
        let bulge_count = if flag & 16 != 0 { bs.bit_long()? } else { 0 };
        let (mut id_count, mut width_count) = (0, 0);
        if self.r2010 {
            if flag & 1024 != 0 {
                id_count = bs.bit_long()?;
            }
            if flag & 32 != 0 {
                width_count = bs.bit_long()?;
            }
        }
        let mut last = (bs.float()?, bs.float()?);
        let mut vertices = vec![last];
        for _ in 1..count {
            let x = bs.bit_double_default(last.0)?;
            last = (x, bs.bit_double_default(last.1)?);
            vertices.push(last);
        }
        let bulges = (0..bulge_count).map(|_| bs.bit_double()).collect::<Result<Vec<_>, _>>()?;
        for _ in 0..id_count {
            bs.bit_long()?;
        }
        let widths = (0..width_count).map(|_| Ok((bs.bit_double()?, bs.bit_double()?))).collect::<Result<Vec<_>, Stop>>()?;
        // the shortest of the lists sets the number of points
        let mut points = Vec::new();
        for (i, v) in vertices.iter().enumerate() {
            let width = if widths.is_empty() { Some(&(0.0, 0.0)) } else { widths.get(i) };
            let bulge = if bulges.is_empty() { Some(&0.0) } else { bulges.get(i) };
            let (Some(w), Some(b)) = (width, bulge) else { break };
            points.push([v.0, v.1, w.0, w.1, *b]);
        }
        let extrusion = factory::extrusion(extrusion);
        let data = Data::LwPolyline { points, flags: i64::from(flag & 512 != 0), const_width, elevation, extrusion };
        self.new_entity("LWPOLYLINE", data).map(Some)
    }

    fn mesh(&self, data: &[u8]) -> Result<Option<Entity>, Stop> {
        let mut bs = ByteStream::new(data);
        let size = bs.longs::<8>()?;
        let (rows, columns) = (i64::from(size[0]), i64::from(size[1]));
        let edges = (rows - 1) * columns + (columns - 1) * rows;
        let faces = (rows - 1) * (columns - 1);
        let mut vertices = Vec::new();
        for _ in 0..u64::from(size[0]) * u64::from(size[1]) {
            vertices.push(vertex(bs.vertex()?, 64));
        }
        mesh_traits(&mut bs, edges, faces)?;
        if vertices.is_empty() {
            return Ok(None);
        }
        self.polyline_of(16, vertices, rows, columns).map(Some)
    }

    fn shell(&self, data: &[u8]) -> Result<Option<Entity>, Stop> {
        let mut bs = ByteStream::new(data);
        let mut corners = Vec::new();
        for _ in 0..bs.long()? {
            corners.push(bs.vertex()?);
        }
        let entries = i64::from(bs.long()?);
        let (mut read, mut edges) = (0, 0);
        let mut faces: Vec<Vec<Vec3>> = Vec::new();
        while read < entries {
            let count = i64::from(bs.signed_long()?).abs();
            read += 1 + count;
            let mut indices = Vec::new();
            for _ in 0..count {
                indices.push(bs.long()?);
            }
            edges += count;
            let face = indices.iter().map(|i| corners.get(*i as usize).copied()).collect::<Option<Vec<_>>>();
            faces.push(face.ok_or_else(|| other("list index out of range"))?);
        }
        mesh_traits(&mut bs, edges, faces.len() as i64)?;
        // `append_faces` and `optimize`: a vertex once for all faces, its coordinates to six places
        let mut vertices: Vec<Vertex> = Vec::new();
        let mut places: std::collections::HashMap<[u64; 3], i64> = std::collections::HashMap::new();
        let mut records = Vec::new();
        for face in &faces {
            let mut record = vertex(NULLVEC, 128);
            for (corner, index) in face.iter().zip(&mut record.indices) {
                let place = [corner.x, corner.y, corner.z].map(|c| (vecscribe_geometry::python::round_to(c, 6) + 0.0).to_bits());
                *index = *places.entry(place).or_insert_with(|| {
                    vertices.push(vertex(*corner, 192));
                    vertices.len() as i64
                });
            }
            records.push(record);
        }
        if records.is_empty() {
            return Ok(None);
        }
        let (m_count, n_count) = (vertices.len() as i64, records.len() as i64);
        vertices.extend(records);
        self.polyline_of(64, vertices, m_count, n_count).map(Some)
    }

    fn text(&self, data: &[u8], unicode: bool) -> Result<Entity, Stop> {
        let mut bs = ByteStream::new(data);
        let (insert, normal, direction) = (bs.vertex()?, bs.vertex()?, bs.vertex()?);
        let v = bs.floats::<24>()?;
        let text = bs.string(unicode, self.page)?.unwrap_or_default();
        self.text_entity(&text, insert, normal, direction, [v[0], v[1], v[2]], 0)
    }

    fn text2(&self, data: &[u8], unicode: bool) -> Result<Entity, Stop> {
        let mut bs = ByteStream::new(data);
        let (insert, normal, direction) = (bs.vertex()?, bs.vertex()?, bs.vertex()?);
        let text = bs.string(unicode, self.page)?.unwrap_or_default();
        bs.longs::<8>()?;
        let v = bs.floats::<32>()?;
        let flags = bs.longs::<20>()?;
        if unicode {
            bs.longs::<16>()?;
        }
        // the names of the fonts: one that is not of the encoding ends their reading
        for _ in 0..if unicode { 3 } else { 2 } {
            if bs.string(unicode, self.page)?.is_none() {
                break;
            }
        }
        let generation = 2 * i64::from(flags[0]) + 4 * i64::from(flags[1]);
        self.text_entity(&text, insert, normal, direction, [v[0], v[1], v[2]], generation)
    }

    fn text_entity(
        &self,
        text: &str,
        insert: Vec3,
        normal: Vec3,
        direction: Vec3,
        [height, width, oblique]: [f64; 3],
        generation: i64,
    ) -> Result<Entity, Stop> {
        let text = if text.contains(['\n', '\r']) || text.ends_with('^') {
            text.replace(['\n', '\r'], "").trim_end_matches('^').to_owned()
        } else {
            text.to_owned()
        };
        let t = Text {
            insert,
            height: if height > 0.0 { height } else { 2.5 },
            text,
            rotation: direction.angle_deg(),
            oblique: oblique * RAD2DEG,
            width: if width > 0.0 { width } else { 1.0 },
            text_generation_flag: if matches!(generation, 2 | 4 | 6) { generation } else { 0 },
            extrusion: factory::extrusion(normal),
            ..Text::default()
        };
        self.new_entity("TEXT", Data::Text(t))
    }

    fn xline(&self, data: &[u8], kind: &str) -> Result<Entity, Stop> {
        let mut bs = ByteStream::new(data);
        let start = bs.vertex()?;
        let direction = bs.vertex()? - start;
        if direction.magnitude() == 0.0 {
            return Err(other("float division"));
        }
        self.new_entity(kind, Data::XLine { start, unit_vector: direction.normalize(1.0) })
    }
}

fn vertex(location: Vec3, flags: i64) -> Vertex {
    Vertex {
        location,
        placed: true,
        start_width: 0.0,
        end_width: 0.0,
        bulge: 0.0,
        flags,
        start_width_set: false,
        end_width_set: false,
        indices: [0; 4],
    }
}

/// `OCS(extrusion)`.
fn ocs_of(extrusion: Vec3) -> Result<Ocs, Stop> {
    if extrusion.magnitude() == 0.0 { Err(other("float division")) } else { Ok(Ocs::new(extrusion)) }
}

/// `_load_vertices`: the vertices after their number, the normal after them left out.
fn load_vertices(data: &[u8], normal: bool) -> Result<Vec<Vec3>, Stop> {
    let mut bs = ByteStream::new(data);
    let count = u64::from(bs.long()?) + u64::from(normal);
    let mut out = Vec::new();
    for _ in 0..count {
        out.push(bs.vertex()?);
    }
    if normal {
        out.pop();
    }
    Ok(out)
}

/// `read_mesh_traits`: nothing of them is drawn, but the end of the data in them stops the graphic, unless it comes
/// within a value.
fn mesh_traits(bs: &mut ByteStream, edges: i64, faces: i64) -> Result<(), Stop> {
    let mut read = || -> Result<(), Stop> {
        let mut traits = |bits: &[u32], count: i64| -> Result<(), Stop> {
            let flags = bs.long()?;
            for bit in bits {
                if flags & bit != 0 {
                    for _ in 0..count {
                        if *bit == 0x80 {
                            bs.vertex()?;
                        } else {
                            bs.long()?;
                        }
                    }
                }
            }
            Ok(())
        };
        traits(&[0x01, 0x02, 0x04, 0x20, 0x40], edges)?;
        traits(&[0x01, 0x02, 0x20, 0x80, 0x40], faces)
    };
    match read() {
        Err(Stop::Struct(_)) => Ok(()),
        result => result,
    }
}

/// A `ConstructionRay`: its place and direction, with its slope and height at 0 unless it is vertical.
struct Ray {
    location: Vec2,
    direction: Vec2,
    angle: f64,
    line: Option<(f64, f64)>,
    horizontal: bool,
}

impl Ray {
    fn new(location: Vec2, direction: Vec2, angle: f64) -> Self {
        let line = (direction.x.abs() > 1e-12).then(|| {
            let slope = direction.y / direction.x;
            (slope, location.y - slope * location.x)
        });
        Self { location, direction, angle, line, horizontal: direction.y.abs() <= 1e-12 }
    }

    fn through(p1: Vec2, p2: Vec2) -> Result<Self, Stop> {
        let d = if p1.x < p2.x { p2 - p1 } else { p1 - p2 };
        if d.magnitude() == 0.0 {
            return Err(other("float division"));
        }
        let direction = d.normalize(1.0);
        Ok(Self::new(p1, direction, direction.angle()))
    }

    fn orthogonal(&self, location: Vec2) -> Self {
        let angle = self.angle + PI / 2.0;
        Self::new(location, Vec2::from_angle(angle, 1.0), angle)
    }

    fn intersect(&self, o: &Self) -> Result<Vec2, Stop> {
        let parallel = match (self.line, o.line) {
            (None, None) => true,
            (None, _) | (_, None) => false,
            (Some((a, _)), Some((b, _))) => {
                if self.horizontal {
                    o.horizontal
                } else {
                    isclose(a, b, 1e-9, 1e-12)
                }
            }
        };
        if parallel {
            return Err(other("Rays are parallel"));
        }
        let yof = |ray: &Self, x: f64| match ray.line {
            _ if ray.horizontal => ray.location.y,
            Some((slope, yof0)) => yof0 + x * slope,
            None => ray.location.y,
        };
        let xof = |ray: &Self, y: f64| match ray.line {
            Some((slope, yof0)) if !ray.horizontal => Ok((y - yof0) / slope),
            Some(_) => Err(other("")),
            None => Ok(ray.location.x),
        };
        if self.line.is_none() {
            let x = self.location.x;
            return Ok(Vec2::new(x, yof(o, x)));
        }
        if o.line.is_none() {
            let x = o.location.x;
            return Ok(Vec2::new(x, yof(self, x)));
        }
        if self.horizontal {
            let y = self.location.y;
            return Ok(Vec2::new(xof(o, y)?, y));
        }
        if o.horizontal {
            let y = o.location.y;
            return Ok(Vec2::new(xof(self, y)?, y));
        }
        let d = o.location - self.location;
        let (d1, d2) = (self.direction, o.direction);
        let denominator = d1.x * d2.y - d1.y * d2.x;
        if denominator == 0.0 {
            return Err(other("float division by zero"));
        }
        let t = (d.x * d2.y - d.y * d2.x) / denominator;
        Ok(self.location + d1 * t)
    }
}

/// `ConstructionCircle.from_3p`: the centre and the radius.
fn circle_from_3p(p1: Vec2, p2: Vec2, p3: Vec2) -> Result<(Vec2, f64), Stop> {
    let ray1 = Ray::through(p1, p2)?.orthogonal(p1.lerp(p2, 0.5));
    let ray2 = Ray::through(p1, p3)?.orthogonal(p1.lerp(p3, 0.5));
    let center = ray1.intersect(&ray2)?;
    let radius = center.distance(p1);
    if radius <= 0.0 {
        return Err(other("Radius has to be > 0."));
    }
    Ok((center, radius))
}

/// The message of an exception of `entity.transform(m)`.
pub(crate) fn transform_message(e: &Entity, error: TransformError) -> String {
    match error {
        TransformError::Fail(_, message) => message,
        TransformError::NonUniformScaling => match e.kind.as_str() {
            "CIRCLE" | "ARC" => "CIRCLE/ARC does not support non uniform scaling".to_owned(),
            "LWPOLYLINE" => "LWPOLYLINE containing arcs (bulges) does not support non uniform scaling".to_owned(),
            "POLYLINE" => "2D POLYLINE containing arcs (bulges) does not support non uniform scaling".to_owned(),
            _ => "MULTILEADER does not support non-uniform scaling".to_owned(),
        },
        TransformError::NotImplemented | TransformError::InsertTransformation => String::new(),
    }
}
