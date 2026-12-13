//! Gives a Rust static library its own copy of every symbol it defines.
//!
//! Port of the rename part of rustc's `-Zstaticlib-rename-internal-symbols`
//! ([`symbol_edit.rs`](https://github.com/rust-lang/rust/blob/3aa45f97984a5683689fc37b8c754fa9a152351a/compiler/rustc_codegen_ssa/src/back/symbol_edit.rs)):
//! the string table is copied to the end of the object with the new names
//! appended, and only the name offsets of the renamed symbols change, so
//! sections, COMDAT groups and relocations stay untouched.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::mem::{offset_of, size_of};

use anyhow::{Context, Result, bail};
use ar_archive_writer::{ArchiveKind, DEFAULT_OBJECT_READER, NewArchiveMember};
use object::read::archive::ArchiveFile;
use object::read::elf::{FileHeader, SectionHeader as _, Sym as _};
use object::read::macho::{MachHeader, Nlist as _};
use object::{Endianness, FileKind, elf, macho};

/// Appends `suffix` to the name of every global symbol `archive` defines, in
/// the definitions and in the references to them. `keep` is the C name of the
/// only symbol left as is. The symbols named in `shared` (C names) keep their
/// name too, and their definitions become weak, so the linker keeps a single
/// copy when several archives define them.
pub(crate) fn isolate_archive(
    archive: &[u8],
    keep: &str,
    shared: &[&str],
    suffix: &str,
) -> Result<Vec<u8>> {
    let members = read_members(archive)?;

    let mut skip: BTreeSet<&[u8]> = shared.iter().map(|name| name.as_bytes()).collect();
    skip.insert(keep.as_bytes());
    let mut defined = BTreeSet::new();
    for member in &members {
        member
            .format
            .collect_defined(member.data, &skip, &mut defined)
            .with_context(|| format!("Failed to read the symbols of {}", member.name))?;
    }
    let shared: BTreeSet<&[u8]> = shared.iter().map(|name| name.as_bytes()).collect();

    let renamed = members
        .iter()
        .map(|member| {
            let data = member
                .format
                .rename(member.data, &defined, suffix.as_bytes())
                .with_context(|| format!("Failed to rename the symbols of {}", member.name))?;
            let data = member
                .format
                .weaken(&data, &shared)
                .with_context(|| format!("Failed to weaken the symbols of {}", member.name))?;
            Ok(NewArchiveMember::new(
                data,
                &DEFAULT_OBJECT_READER,
                member.name.clone(),
            ))
        })
        .collect::<Result<Vec<_>>>()?;

    let kind = match members.first().map(|member| member.format) {
        Some(Format::MachO32 | Format::MachO64) => ArchiveKind::Darwin,
        _ => ArchiveKind::Gnu,
    };
    let mut out = Cursor::new(Vec::new());
    ar_archive_writer::write_archive_to_stream(&mut out, &renamed, kind, false, None)
        .context("Failed to write the static library")?;
    Ok(out.into_inner())
}

struct Member<'data> {
    name: String,
    format: Format,
    data: &'data [u8],
}

#[derive(Clone, Copy)]
enum Format {
    Elf32,
    Elf64,
    MachO32,
    MachO64,
}

impl Format {
    fn collect_defined(
        self,
        data: &[u8],
        skip: &BTreeSet<&[u8]>,
        out: &mut BTreeSet<Vec<u8>>,
    ) -> Result<()> {
        match self {
            Self::Elf32 => collect_elf::<elf::FileHeader32<Endianness>>(data, skip, out),
            Self::Elf64 => collect_elf::<elf::FileHeader64<Endianness>>(data, skip, out),
            Self::MachO32 => collect_macho::<macho::MachHeader32<Endianness>>(data, skip, out),
            Self::MachO64 => collect_macho::<macho::MachHeader64<Endianness>>(data, skip, out),
        }
    }

    fn weaken(self, data: &[u8], names: &BTreeSet<&[u8]>) -> Result<Vec<u8>> {
        match self {
            Self::Elf32 => weaken_elf::<elf::FileHeader32<Endianness>>(data, names),
            Self::Elf64 => weaken_elf::<elf::FileHeader64<Endianness>>(data, names),
            Self::MachO32 => weaken_macho::<macho::MachHeader32<Endianness>>(data, names),
            Self::MachO64 => weaken_macho::<macho::MachHeader64<Endianness>>(data, names),
        }
    }

    fn rename(self, data: &[u8], names: &BTreeSet<Vec<u8>>, suffix: &[u8]) -> Result<Vec<u8>> {
        match self {
            Self::Elf32 => rename_elf::<elf::FileHeader32<Endianness>>(data, names, suffix),
            Self::Elf64 => rename_elf::<elf::FileHeader64<Endianness>>(data, names, suffix),
            Self::MachO32 => rename_macho::<macho::MachHeader32<Endianness>>(data, names, suffix),
            Self::MachO64 => rename_macho::<macho::MachHeader64<Endianness>>(data, names, suffix),
        }
    }
}

fn read_members(archive: &[u8]) -> Result<Vec<Member<'_>>> {
    let parsed = ArchiveFile::parse(archive).context("Failed to parse the static library")?;
    parsed
        .members()
        .map(|member| {
            let member = member.context("Failed to read a static library member")?;
            let name = String::from_utf8_lossy(member.name()).into_owned();
            let data = member
                .data(archive)
                .with_context(|| format!("Failed to read {name}"))?;
            let format = match FileKind::parse(data) {
                Ok(FileKind::Elf32) => Format::Elf32,
                Ok(FileKind::Elf64) => Format::Elf64,
                Ok(FileKind::MachO32) => Format::MachO32,
                Ok(FileKind::MachO64) => Format::MachO64,
                _ => bail!(
                    "{name} is not an ELF or Mach-O object file (LLVM bitcode from `-C linker-plugin-lto` is not supported)"
                ),
            };
            Ok(Member { name, format, data })
        })
        .collect()
}

fn collect_elf<Elf: FileHeader<Endian = Endianness>>(
    data: &[u8],
    skip: &BTreeSet<&[u8]>,
    out: &mut BTreeSet<Vec<u8>>,
) -> Result<()> {
    let header = Elf::parse(data)?;
    let endian = header.endian()?;
    let symtab = header
        .sections(endian, data)?
        .symbols(endian, data, elf::SHT_SYMTAB)?;
    for sym in symtab.iter() {
        if !matches!(sym.st_bind(), elf::STB_GLOBAL | elf::STB_WEAK) || sym.is_undefined(endian) {
            continue;
        }
        let name = sym.name(endian, symtab.strings())?;
        if !skip.contains(name) {
            out.insert(name.to_vec());
        }
    }
    Ok(())
}

fn rename_elf<Elf: FileHeader<Endian = Endianness>>(
    data: &[u8],
    names: &BTreeSet<Vec<u8>>,
    suffix: &[u8],
) -> Result<Vec<u8>>
where
    u64: From<Elf::Word>,
{
    let header = Elf::parse(data)?;
    let endian = header.endian()?;
    let is_64 = header.is_type_64();
    let sections = header.sections(endian, data)?;
    let symtab = sections.symbols(endian, data, elf::SHT_SYMTAB)?;

    let st_name = if is_64 {
        offset_of!(elf::Sym64<Endianness>, st_name)
    } else {
        offset_of!(elf::Sym32<Endianness>, st_name)
    };
    let mut renames = Vec::new();
    for sym in symtab.iter() {
        if !matches!(sym.st_bind(), elf::STB_GLOBAL | elf::STB_WEAK) {
            continue;
        }
        let name = sym.name(endian, symtab.strings())?;
        if names.contains(name) {
            renames.push((offset_in(data, sym) + st_name, name));
        }
    }
    if renames.is_empty() {
        return Ok(data.to_vec());
    }

    let strtab_index = symtab.string_section();
    let strtab = append_names(
        sections.section(strtab_index)?.data(endian, data)?,
        &renames,
        suffix,
    );

    let entry_size = size_of::<Elf::SectionHeader>();
    let table_size = sections.len() * entry_size;
    let old_shoff = usize::try_from(u64::from(header.e_shoff(endian)))?;
    let strtab_offset = data.len();
    let shoff = (strtab_offset + strtab.bytes.len()).next_multiple_of(8);
    let strtab_header = shoff + strtab_index.0 * entry_size;

    let headers = data
        .get(old_shoff..)
        .and_then(|rest| rest.get(..table_size))
        .context("Section headers out of bounds")?;
    let mut out = Vec::with_capacity(shoff + table_size);
    out.extend_from_slice(data);
    out.extend_from_slice(&strtab.bytes);
    out.resize(shoff, 0);
    out.extend_from_slice(headers);
    if is_64 {
        write_u64(
            &mut out,
            offset_of!(elf::FileHeader64<Endianness>, e_shoff),
            shoff,
            endian,
        )?;
        write_u64(
            &mut out,
            strtab_header + offset_of!(elf::SectionHeader64<Endianness>, sh_offset),
            strtab_offset,
            endian,
        )?;
        write_u64(
            &mut out,
            strtab_header + offset_of!(elf::SectionHeader64<Endianness>, sh_size),
            strtab.bytes.len(),
            endian,
        )?;
    } else {
        write_u32(
            &mut out,
            offset_of!(elf::FileHeader32<Endianness>, e_shoff),
            shoff,
            endian,
        )?;
        write_u32(
            &mut out,
            strtab_header + offset_of!(elf::SectionHeader32<Endianness>, sh_offset),
            strtab_offset,
            endian,
        )?;
        write_u32(
            &mut out,
            strtab_header + offset_of!(elf::SectionHeader32<Endianness>, sh_size),
            strtab.bytes.len(),
            endian,
        )?;
    }
    for (at, name) in renames {
        write_u32(&mut out, at, strtab.offsets[name], endian)?;
    }
    Ok(out)
}

struct MachSymtab<'data, Mach: MachHeader> {
    endian: Endianness,
    command: &'data macho::SymtabCommand<Endianness>,
    command_offset: usize,
    symbols: object::read::macho::SymbolTable<'data, Mach, &'data [u8]>,
}

fn macho_symtab<Mach: MachHeader<Endian = Endianness>>(
    data: &[u8],
) -> Result<Option<MachSymtab<'_, Mach>>> {
    let header = Mach::parse(data, 0)?;
    let endian = header.endian()?;
    let mut commands = header.load_commands(endian, data, 0)?;
    while let Some(command) = commands.next()? {
        if let Some(symtab) = command.symtab()? {
            return Ok(Some(MachSymtab {
                endian,
                command: symtab,
                command_offset: offset_in(data, command.raw_data()),
                symbols: symtab.symbols(endian, data)?,
            }));
        }
    }
    Ok(None)
}

fn collect_macho<Mach: MachHeader<Endian = Endianness>>(
    data: &[u8],
    skip: &BTreeSet<&[u8]>,
    out: &mut BTreeSet<Vec<u8>>,
) -> Result<()> {
    let Some(symtab) = macho_symtab::<Mach>(data)? else {
        return Ok(());
    };
    for nlist in symtab.symbols.iter() {
        if nlist.is_stab() || !nlist.n_type().is_ext() || nlist.is_undefined() {
            continue;
        }
        let name = nlist.name(symtab.endian, symtab.symbols.strings())?;
        if !name
            .strip_prefix(b"_")
            .is_some_and(|name| skip.contains(name))
        {
            out.insert(name.to_vec());
        }
    }
    Ok(())
}

fn rename_macho<Mach: MachHeader<Endian = Endianness>>(
    data: &[u8],
    names: &BTreeSet<Vec<u8>>,
    suffix: &[u8],
) -> Result<Vec<u8>> {
    let Some(symtab) = macho_symtab::<Mach>(data)? else {
        return Ok(data.to_vec());
    };
    let endian = symtab.endian;

    let n_strx = if Mach::parse(data, 0)?.is_type_64() {
        offset_of!(macho::Nlist64<Endianness>, n_strx)
    } else {
        offset_of!(macho::Nlist32<Endianness>, n_strx)
    };
    let mut renames = Vec::new();
    for nlist in symtab.symbols.iter() {
        if nlist.is_stab() || !nlist.n_type().is_ext() {
            continue;
        }
        let name = nlist.name(endian, symtab.symbols.strings())?;
        if names.contains(name) {
            renames.push((offset_in(data, nlist) + n_strx, name));
        }
    }
    if renames.is_empty() {
        return Ok(data.to_vec());
    }

    let old_offset = symtab.command.stroff.get(endian) as usize;
    let old_size = symtab.command.strsize.get(endian) as usize;
    let strtab = append_names(
        data.get(old_offset..)
            .and_then(|rest| rest.get(..old_size))
            .context("String table out of bounds")?,
        &renames,
        suffix,
    );

    let strtab_offset = data.len();
    let mut out = Vec::with_capacity(strtab_offset + strtab.bytes.len());
    out.extend_from_slice(data);
    out.extend_from_slice(&strtab.bytes);
    write_u32(
        &mut out,
        symtab.command_offset + offset_of!(macho::SymtabCommand<Endianness>, stroff),
        strtab_offset,
        endian,
    )?;
    write_u32(
        &mut out,
        symtab.command_offset + offset_of!(macho::SymtabCommand<Endianness>, strsize),
        strtab.bytes.len(),
        endian,
    )?;
    for (at, name) in renames {
        write_u32(&mut out, at, strtab.offsets[name], endian)?;
    }
    Ok(out)
}

/// Gives the ELF definitions of `names` the `STB_WEAK` binding.
fn weaken_elf<Elf: FileHeader<Endian = Endianness>>(
    data: &[u8],
    names: &BTreeSet<&[u8]>,
) -> Result<Vec<u8>> {
    let header = Elf::parse(data)?;
    let endian = header.endian()?;
    let symtab = header
        .sections(endian, data)?
        .symbols(endian, data, elf::SHT_SYMTAB)?;
    let st_info = if header.is_type_64() {
        offset_of!(elf::Sym64<Endianness>, st_info)
    } else {
        offset_of!(elf::Sym32<Endianness>, st_info)
    };
    let mut out = data.to_vec();
    for sym in symtab.iter() {
        if sym.st_bind() != elf::STB_GLOBAL || sym.is_undefined(endian) {
            continue;
        }
        if names.contains(sym.name(endian, symtab.strings())?) {
            out[offset_in(data, sym) + st_info] =
                elf::SymbolInfo::new(elf::STB_WEAK, sym.st_type()).0;
        }
    }
    Ok(out)
}

/// Sets `N_WEAK_DEF` on the Mach-O definitions of `names` (C names).
fn weaken_macho<Mach: MachHeader<Endian = Endianness>>(
    data: &[u8],
    names: &BTreeSet<&[u8]>,
) -> Result<Vec<u8>> {
    let Some(symtab) = macho_symtab::<Mach>(data)? else {
        return Ok(data.to_vec());
    };
    let endian = symtab.endian;
    let n_desc = if Mach::parse(data, 0)?.is_type_64() {
        offset_of!(macho::Nlist64<Endianness>, n_desc)
    } else {
        offset_of!(macho::Nlist32<Endianness>, n_desc)
    };
    let mut out = data.to_vec();
    for nlist in symtab.symbols.iter() {
        if nlist.is_stab() || !nlist.n_type().is_ext() || nlist.is_undefined() {
            continue;
        }
        let name = nlist.name(endian, symtab.symbols.strings())?;
        if name
            .strip_prefix(b"_")
            .is_some_and(|name| names.contains(name))
        {
            let desc = nlist.n_desc(endian).0 | macho::N_WEAK_DEF.0;
            let bytes = match endian {
                Endianness::Little => desc.to_le_bytes(),
                Endianness::Big => desc.to_be_bytes(),
            };
            let at = offset_in(data, nlist) + n_desc;
            out[at..at + 2].copy_from_slice(&bytes);
        }
    }
    Ok(out)
}

fn offset_in<T: ?Sized>(data: &[u8], item: &T) -> usize {
    std::ptr::from_ref(item).cast::<u8>().addr() - data.as_ptr().addr()
}

struct Strtab<'a> {
    bytes: Vec<u8>,
    offsets: BTreeMap<&'a [u8], usize>,
}

fn append_names<'a>(strtab: &[u8], renames: &[(usize, &'a [u8])], suffix: &[u8]) -> Strtab<'a> {
    let mut bytes = strtab.to_vec();
    let mut offsets = BTreeMap::new();
    for &(_, name) in renames {
        offsets.entry(name).or_insert_with(|| {
            let offset = bytes.len();
            bytes.extend_from_slice(name);
            bytes.extend_from_slice(suffix);
            bytes.push(0);
            offset
        });
    }
    Strtab { bytes, offsets }
}

fn write_u32(out: &mut [u8], at: usize, value: usize, endian: Endianness) -> Result<()> {
    let value = u32::try_from(value).context("Object larger than 4 GiB")?;
    let bytes = match endian {
        Endianness::Little => value.to_le_bytes(),
        Endianness::Big => value.to_be_bytes(),
    };
    out.get_mut(at..)
        .and_then(|rest| rest.get_mut(..4))
        .context("Write out of bounds")?
        .copy_from_slice(&bytes);
    Ok(())
}

fn write_u64(out: &mut [u8], at: usize, value: usize, endian: Endianness) -> Result<()> {
    let value = u64::try_from(value)?;
    let bytes = match endian {
        Endianness::Little => value.to_le_bytes(),
        Endianness::Big => value.to_be_bytes(),
    };
    out.get_mut(at..)
        .and_then(|rest| rest.get_mut(..8))
        .context("Write out of bounds")?
        .copy_from_slice(&bytes);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use object::write::{Comdat, Object, Relocation, StandardSection, Symbol, SymbolSection};
    use object::{
        Architecture, BinaryFormat, ComdatKind, Object as _, ObjectComdat as _, ObjectSection as _,
        ObjectSymbol as _, RelocationEncoding, RelocationFlags, RelocationKind, RelocationTarget,
        SectionKind, SymbolFlags, SymbolKind, SymbolScope,
    };

    fn symbol(name: &str, section: SymbolSection, weak: bool) -> Symbol {
        Symbol {
            name: name.as_bytes().to_vec(),
            value: 0,
            size: 0,
            kind: SymbolKind::Text,
            scope: SymbolScope::Linkage,
            weak,
            section,
            flags: SymbolFlags::None,
        }
    }

    fn definitions(format: BinaryFormat, arch: Architecture) -> Vec<u8> {
        let mut obj = Object::new(format, arch, Endianness::Little);
        let text = obj.section_id(StandardSection::Text);
        obj.append_section_data(text, &[0; 16], 16);
        for name in ["ext_get_module", "helper"] {
            obj.add_symbol(symbol(name, SymbolSection::Section(text), false));
        }
        let mut local = symbol("local_fn", SymbolSection::Section(text), false);
        local.scope = SymbolScope::Compilation;
        obj.add_symbol(local);
        if format == BinaryFormat::Elf {
            let section =
                obj.add_section(Vec::new(), b".data.DW.ref.x".to_vec(), SectionKind::Data);
            obj.append_section_data(section, &[0; 8], 8);
            let weak = obj.add_symbol(symbol("DW.ref.x", SymbolSection::Section(section), true));
            obj.add_comdat(Comdat {
                kind: ComdatKind::Any,
                symbol: weak,
                sections: vec![section],
            });
        }
        obj.write().unwrap()
    }

    fn references(format: BinaryFormat, arch: Architecture) -> Vec<u8> {
        let mut obj = Object::new(format, arch, Endianness::Little);
        let text = obj.section_id(StandardSection::Text);
        obj.append_section_data(text, &[0; 16], 16);
        for (offset, name) in [(0, "helper"), (8, "printf")] {
            let target = obj.add_symbol(symbol(name, SymbolSection::Undefined, false));
            obj.add_relocation(
                text,
                Relocation {
                    offset,
                    symbol: target,
                    addend: 0,
                    flags: RelocationFlags::Generic {
                        kind: RelocationKind::Absolute,
                        encoding: RelocationEncoding::Generic,
                        size: 32,
                    },
                },
            )
            .unwrap();
        }
        obj.write().unwrap()
    }

    fn archive(kind: ArchiveKind, members: Vec<(&str, Vec<u8>)>) -> Vec<u8> {
        let members: Vec<_> = members
            .into_iter()
            .map(|(name, data)| {
                NewArchiveMember::new(data, &DEFAULT_OBJECT_READER, name.to_owned())
            })
            .collect();
        let mut out = Cursor::new(Vec::new());
        ar_archive_writer::write_archive_to_stream(&mut out, &members, kind, false, None).unwrap();
        out.into_inner()
    }

    #[derive(Debug, PartialEq)]
    struct Member {
        defined: BTreeSet<String>,
        undefined: BTreeSet<String>,
        relocation_targets: BTreeSet<String>,
        comdats: Vec<String>,
    }

    fn inspect(archive: &[u8]) -> (Vec<Member>, BTreeSet<String>) {
        let parsed = ArchiveFile::parse(archive).unwrap();
        let members = parsed
            .members()
            .map(|member| {
                let file = object::File::parse(member.unwrap().data(archive).unwrap()).unwrap();
                let name_of = |index| {
                    file.symbol_by_index(index)
                        .unwrap()
                        .name()
                        .unwrap()
                        .to_owned()
                };
                let (undefined, defined) = file
                    .symbols()
                    .filter(|sym| {
                        !sym.name().unwrap().is_empty() && sym.kind() != SymbolKind::Section
                    })
                    .partition::<Vec<_>, _>(object::ObjectSymbol::is_undefined);
                Member {
                    defined: defined
                        .iter()
                        .map(|sym| sym.name().unwrap().to_owned())
                        .collect(),
                    undefined: undefined
                        .iter()
                        .map(|sym| sym.name().unwrap().to_owned())
                        .collect(),
                    relocation_targets: file
                        .sections()
                        .flat_map(|section| section.relocations().collect::<Vec<_>>())
                        .map(|(_, reloc)| match reloc.target() {
                            RelocationTarget::Symbol(index) => name_of(index),
                            target => panic!("unexpected relocation target {target:?}"),
                        })
                        .collect(),
                    comdats: file
                        .comdats()
                        .map(|comdat| name_of(comdat.symbol()))
                        .collect(),
                }
            })
            .collect();
        let index = parsed
            .symbols()
            .unwrap()
            .unwrap()
            .map(|sym| String::from_utf8(sym.unwrap().name().to_vec()).unwrap())
            .collect();
        (members, index)
    }

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    #[test]
    fn elf_renames_definitions_references_and_comdat_but_keeps_entry_point() {
        let input = archive(
            ArchiveKind::Gnu,
            vec![
                (
                    "defs.o",
                    definitions(BinaryFormat::Elf, Architecture::X86_64),
                ),
                (
                    "refs.o",
                    references(BinaryFormat::Elf, Architecture::X86_64),
                ),
            ],
        );

        let (members, index) =
            inspect(&isolate_archive(&input, "ext_get_module", &[], ".ext").unwrap());

        assert_eq!(
            members,
            [
                Member {
                    defined: set(&["DW.ref.x.ext", "ext_get_module", "helper.ext", "local_fn"]),
                    undefined: set(&[]),
                    relocation_targets: set(&[]),
                    comdats: vec!["DW.ref.x.ext".to_owned()],
                },
                Member {
                    defined: set(&[]),
                    undefined: set(&["helper.ext", "printf"]),
                    relocation_targets: set(&["helper.ext", "printf"]),
                    comdats: vec![],
                },
            ]
        );
        assert_eq!(
            index,
            set(&["DW.ref.x.ext", "ext_get_module", "helper.ext"])
        );
    }

    #[test]
    fn elf32_renames_definitions_and_references() {
        let input = archive(
            ArchiveKind::Gnu,
            vec![
                ("defs.o", definitions(BinaryFormat::Elf, Architecture::I386)),
                ("refs.o", references(BinaryFormat::Elf, Architecture::I386)),
            ],
        );

        let (members, _) =
            inspect(&isolate_archive(&input, "ext_get_module", &[], ".ext").unwrap());

        assert_eq!(
            members[0].defined,
            set(&["DW.ref.x.ext", "ext_get_module", "helper.ext", "local_fn"])
        );
        assert_eq!(
            members[1].relocation_targets,
            set(&["helper.ext", "printf"])
        );
    }

    #[test]
    fn macho_keeps_underscored_entry_point_and_renames_the_rest() {
        let input = archive(
            ArchiveKind::Darwin,
            vec![
                (
                    "defs.o",
                    definitions(BinaryFormat::MachO, Architecture::X86_64),
                ),
                (
                    "refs.o",
                    references(BinaryFormat::MachO, Architecture::X86_64),
                ),
            ],
        );

        let (members, index) =
            inspect(&isolate_archive(&input, "ext_get_module", &[], ".ext").unwrap());

        assert_eq!(
            members[0].defined,
            set(&["_ext_get_module", "_helper.ext", "_local_fn"])
        );
        assert_eq!(members[1].undefined, set(&["_helper.ext", "_printf"]));
        assert_eq!(
            members[1].relocation_targets,
            set(&["_helper.ext", "_printf"])
        );
        assert_eq!(index, set(&["_ext_get_module", "_helper.ext"]));
    }

    fn personality_definition(format: BinaryFormat, arch: Architecture) -> Vec<u8> {
        let mut obj = Object::new(format, arch, Endianness::Little);
        let text = obj.section_id(StandardSection::Text);
        obj.append_section_data(text, &[0; 16], 16);
        for name in ["rust_eh_personality", "helper"] {
            obj.add_symbol(symbol(name, SymbolSection::Section(text), false));
        }
        obj.write().unwrap()
    }

    fn personality_reference(format: BinaryFormat, arch: Architecture) -> Vec<u8> {
        let mut obj = Object::new(format, arch, Endianness::Little);
        let text = obj.section_id(StandardSection::Text);
        obj.append_section_data(text, &[0; 16], 16);
        let target = obj.add_symbol(symbol(
            "rust_eh_personality",
            SymbolSection::Undefined,
            false,
        ));
        obj.add_relocation(
            text,
            Relocation {
                offset: 0,
                symbol: target,
                addend: 0,
                flags: RelocationFlags::Generic {
                    kind: RelocationKind::Absolute,
                    encoding: RelocationEncoding::Generic,
                    size: 32,
                },
            },
        )
        .unwrap();
        obj.write().unwrap()
    }

    /// Names of the weak symbols defined by each member.
    fn weak_definitions(archive: &[u8]) -> Vec<BTreeSet<String>> {
        let parsed = ArchiveFile::parse(archive).unwrap();
        parsed
            .members()
            .map(|member| {
                let file = object::File::parse(member.unwrap().data(archive).unwrap()).unwrap();
                file.symbols()
                    .filter(|sym| !sym.is_undefined() && sym.is_weak())
                    .map(|sym| sym.name().unwrap().to_owned())
                    .collect()
            })
            .collect()
    }

    fn assert_shares_personality(kind: ArchiveKind, format: BinaryFormat, arch: Architecture) {
        let prefix = if format == BinaryFormat::MachO {
            "_"
        } else {
            ""
        };
        let name = |name: &str| format!("{prefix}{name}");
        let input = archive(
            kind,
            vec![
                ("defs.o", personality_definition(format, arch)),
                ("refs.o", personality_reference(format, arch)),
            ],
        );

        let output =
            isolate_archive(&input, "ext_get_module", &["rust_eh_personality"], ".ext").unwrap();
        let (members, index) = inspect(&output);

        let personality = name("rust_eh_personality");
        let helper = name("helper.ext");
        assert_eq!(members[0].defined, set(&[&helper, &personality]));
        assert_eq!(members[1].undefined, set(&[&personality]));
        assert_eq!(members[1].relocation_targets, set(&[&personality]));
        assert_eq!(index, set(&[&helper, &personality]));
        assert_eq!(weak_definitions(&output), [set(&[&personality]), set(&[])]);
    }

    #[test]
    fn elf_shared_symbols_keep_their_name_and_become_weak() {
        assert_shares_personality(ArchiveKind::Gnu, BinaryFormat::Elf, Architecture::X86_64);
    }

    #[test]
    fn elf32_shared_symbols_keep_their_name_and_become_weak() {
        assert_shares_personality(ArchiveKind::Gnu, BinaryFormat::Elf, Architecture::I386);
    }

    #[test]
    fn macho_shared_symbols_keep_their_name_and_become_weak() {
        assert_shares_personality(
            ArchiveKind::Darwin,
            BinaryFormat::MachO,
            Architecture::X86_64,
        );
    }

    #[test]
    fn without_shared_symbols_nothing_becomes_weak() {
        let input = archive(
            ArchiveKind::Darwin,
            vec![(
                "defs.o",
                personality_definition(BinaryFormat::MachO, Architecture::X86_64),
            )],
        );

        let output = isolate_archive(&input, "ext_get_module", &[], ".ext").unwrap();

        assert_eq!(weak_definitions(&output), [set(&[])]);
        assert_eq!(
            inspect(&output).0[0].defined,
            set(&["_helper.ext", "_rust_eh_personality.ext"])
        );
    }

    #[test]
    fn rejects_members_that_are_not_native_objects() {
        let input = archive(ArchiveKind::Gnu, vec![("lib.bc", b"BC\xc0\xde".to_vec())]);

        let error = isolate_archive(&input, "ext_get_module", &[], ".ext").unwrap_err();

        assert!(
            error
                .to_string()
                .contains("lib.bc is not an ELF or Mach-O object file")
        );
    }
}
