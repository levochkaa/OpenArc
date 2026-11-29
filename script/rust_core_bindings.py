#!/usr/bin/env python3
"""Speeds up the Swift bindings UniFFI generates: values are read straight from the buffer UniFFI hands over,
not copied through `Data` one field at a time, and strings decode in place. Crossing the bridge was most of the
cost of passing many records; this makes reading them two to three times faster. Fails when the generated code
no longer has the shape it patches, so a UniFFI update is noticed."""

import sys

path = sys.argv[1]
s = open(path).read()
def cut(a_marker,b_marker,new):
    global s
    a=s.index(a_marker); b=s.index(b_marker,a)
    s=s[:a]+new+s[b:]
cut("fileprivate func readInt<T: FixedWidthInteger>", "// Reads a float at the current offset.", '''fileprivate func readInt<T: FixedWidthInteger>(_ reader: inout (data: Data, offset: Data.Index)) throws -> T {
    let end = reader.offset + MemoryLayout<T>.size
    guard reader.data.count >= end else {
        throw UniffiInternalError.bufferOverflow
    }
    let offset = reader.offset
    let value = reader.data.withUnsafeBytes { $0.loadUnaligned(fromByteOffset: offset, as: T.self) }
    reader.offset = end
    return T(bigEndian: value)
}

// Reads an arbitrary number of bytes, to be used to read
// raw bytes, this is useful when lifting strings
fileprivate func readBytes(_ reader: inout (data: Data, offset: Data.Index), count: Int) throws -> Array<UInt8> {
    let end = reader.offset + count
    guard reader.data.count >= end else {
        throw UniffiInternalError.bufferOverflow
    }
    let offset = reader.offset
    let value = reader.data.withUnsafeBytes { Array($0[offset..<end]) }
    reader.offset = end
    return value
}

// Reads a string's UTF-8 bytes in place, without copying them into an array first.
fileprivate func readString(_ reader: inout (data: Data, offset: Data.Index), count: Int) throws -> String {
    let end = reader.offset + count
    guard reader.data.count >= end else {
        throw UniffiInternalError.bufferOverflow
    }
    let offset = reader.offset
    let value = reader.data.withUnsafeBytes { String(decoding: UnsafeRawBufferPointer(rebasing: $0[offset..<end]), as: UTF8.self) }
    reader.offset = end
    return value
}

''')
old="        return String(decoding: try readBytes(&buf, count: Int(len)), as: UTF8.self)"
assert old in s
s=s.replace(old,"        return try readString(&buf, count: Int(len))")
old = """        let len = Int32(value.utf8.count)
        writeInt(&buf, len)
        writeBytes(&buf, value.utf8)"""
assert old in s
s = s.replace(old, """        var value = value
        value.withUTF8 { bytes in
            writeInt(&buf, Int32(bytes.count))
            buf.append(contentsOf: bytes)
        }""")
old = """fileprivate func createWriter() -> [UInt8] {
    return []
}"""
assert old in s
s = s.replace(old, """fileprivate func createWriter() -> [UInt8] {
    var writer = [UInt8]()
    writer.reserveCapacity(256)
    return writer
}""")
open(path, 'w').write(s)
