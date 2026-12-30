"""An app that owns the clipboard: some text and a 3 MB picture-like format. Prints what is on the clipboard on request."""
import gi, sys
gi.require_version('Gtk', '3.0')
from gi.repository import Gtk, Gdk, GLib
clip = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
if sys.argv[1] == 'own':
    # Python's GTK cannot own a clipboard with several formats, so a file list app is imitated with a picture.
    from gi.repository import GdkPixbuf
    p = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, False, 8, 1000, 1000)
    p.fill(0x336699ff)
    if sys.argv[2] == 'picture':
        clip.set_image(p)
    else:
        clip.set_text(sys.argv[2], -1)
    print('own', flush=True)
    Gtk.main()
else:
    p = clip.wait_for_image() if sys.argv[2] == 'picture' else None
    print(f'picture {p.get_width()}x{p.get_height()}' if p else repr(clip.wait_for_text()))
