"""A desktop portal for a check's own session bus, on the Linux host: FILE. Chrome asks the portal for its file dialog,
and this one answers with FILE after a second, as if the person had chosen it."""

import sys
from pathlib import Path

from gi.repository import Gio, GLib

INTERFACES = Gio.DBusNodeInfo.new_for_xml("""
<node>
  <interface name="org.freedesktop.portal.FileChooser">
    <method name="OpenFile">
      <arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="a{sv}" direction="in"/>
      <arg type="o" direction="out"/>
    </method>
    <property name="version" type="u" access="read"/>
  </interface>
</node>""").interfaces


def open_file(bus, sender, _path, _interface, _method, arguments, invocation) -> None:
    token = arguments.unpack()[2].get("handle_token", "file")
    request = f"/org/freedesktop/portal/desktop/request/{sender[1:].replace('.', '_')}/{token}"
    invocation.return_value(GLib.Variant("(o)", (request,)))

    def answer() -> bool:
        chosen = {"uris": GLib.Variant("as", [Path(sys.argv[1]).as_uri()])}
        bus.emit_signal(sender, request, "org.freedesktop.portal.Request", "Response", GLib.Variant("(ua{sv})", (0, chosen)))
        return False
    # Chrome takes an answer that comes at once for a refusal.
    GLib.timeout_add(1000, answer)


def serve(bus, _name) -> None:
    for interface in INTERFACES:
        bus.register_object("/org/freedesktop/portal/desktop", interface, open_file, lambda *_: GLib.Variant("u", 4), None)


Gio.bus_own_name(Gio.BusType.SESSION, "org.freedesktop.portal.Desktop", Gio.BusNameOwnerFlags.NONE, serve, None, None)
GLib.MainLoop().run()
