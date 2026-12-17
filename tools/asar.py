"""Minimal, multiplatform Electron ASAR reader (pure Python, no dependencies).

ASAR layout:
  uint32 4
  uint32 header_pickle_size
  uint32 header_payload_size
  uint32 json_length
  json header (json_length bytes), padded to 4 bytes
  file data starting at 8 + header_pickle_size
"""
import json
import struct


class AsarArchive:
    def __init__(self, path):
        self.path = path
        self._f = open(path, "rb")
        first = self._f.read(16)
        if len(first) < 16:
            raise ValueError("not an ASAR archive: %s" % path)
        _, pickle_size, _, json_len = struct.unpack("<IIII", first)
        if not (0 < json_len < pickle_size < len(first) + 1 << 30):
            raise ValueError("unsupported or corrupt ASAR header")
        self.header = json.loads(self._f.read(json_len))
        self.base = 8 + pickle_size

    def close(self):
        self._f.close()

    def _lookup(self, member):
        node = self.header
        parts = [p for p in member.replace("\\", "/").split("/") if p]
        for i, part in enumerate(parts):
            files = node.get("files")
            if files is None or part not in files:
                return None
            node = files[part]
            if i < len(parts) - 1 and "files" not in node:
                return None
        return node

    def is_file(self, member):
        node = self._lookup(member)
        return node is not None and "files" not in node

    def exists(self, member):
        return self._lookup(member) is not None

    def read(self, member):
        node = self._lookup(member)
        if node is None or "files" in node:
            raise FileNotFoundError(member)
        if node.get("unpacked"):
            raise ValueError("member is stored outside the ASAR archive: %s" % member)
        if node.get("link"):
            return self.read(node["link"])
        self._f.seek(self.base + int(node["offset"]))
        return self._f.read(int(node["size"]))

    def list_files(self, prefix="", recursive=True):
        prefix = prefix.strip("/")
        node = self.header if not prefix else self._lookup(prefix)
        if node is None or "files" not in node:
            return []
        out = []
        for name, child in node.get("files", {}).items():
            full = prefix + "/" + name if prefix else name
            if "files" in child:
                if recursive:
                    out.extend(self.list_files(full, True))
            else:
                out.append(full)
        return out
