"""The classic dark launcher skin.

The skin owns colours, fonts, the ttk theme, the bundled PNG images and the
borderless main-window chrome. The launcher logic never depends on it: every
widget the launcher configures is still an ordinary Tk widget.

Only Tk 8.6 features available on Windows 7 are used (PNG PhotoImage, canvas
window items, ``overrideredirect``), so the skin runs under the Python 3.8
build that Windows 7 needs.
"""

import os
import sys

WIDTH = 800
HEIGHT = 600
TITLE_H = 28
HEADER_H = 125
NAV_H = 27
BODY_H = 325
FOOTER_H = 95
PANEL_W = 300

BORDER = "#5a564d"
PANEL = "#161410"
PANEL_DEEP = "#0a0a09"
FIELD = "#0e0d0b"
FOOTER = "#1b1a17"
NAV = "#171613"
TEXT = "#d8d1bf"
TEXT_DIM = "#8d877a"
TEXT_DISABLED = "#5c584f"
ACCENT = "#e8822a"
ACCENT_DARK = "#b85f18"
LINE = "#46423a"
BUTTON = "#34312b"
BUTTON_ACTIVE = "#4a463d"
SELECT = "#7a3c12"

_HEADING_FAMILIES = (
    "Bahnschrift SemiBold Condensed", "Bahnschrift Condensed",
    "Franklin Gothic Medium", "Arial Narrow", "Arial")
_BODY_FAMILIES = ("Segoe UI", "Tahoma", "Arial")


def asset_dir():
    """The bundled skin folder, both from source and from a frozen build."""
    base = getattr(sys, "_MEIPASS", None) or os.path.dirname(
        os.path.abspath(__file__))
    return os.path.join(base, "skin")


def _first_family(available, candidates):
    lowered = {name.lower(): name for name in available}
    for candidate in candidates:
        if candidate.lower() in lowered:
            return lowered[candidate.lower()]
    return candidates[-1]


class Skin(object):
    """Shared look for every launcher window."""

    def __init__(self, tk_module, ttk_module, root):
        self._tk = tk_module
        self._ttk = ttk_module
        self.root = root
        self._images = {}
        self._directory = asset_dir()
        try:
            available = root.tk.call("font", "families")
        except Exception:
            available = ()
        heading = _first_family(available, _HEADING_FAMILIES)
        body = _first_family(available, _BODY_FAMILIES)
        # Negative sizes are pixels: the layout is pixel-exact artwork, so the
        # text must not grow with the Tk point scaling.
        self.font_body = (body, -12)
        self.font_small = (body, -11)
        self.font_bold = (body, -12, "bold")
        self.font_heading = (heading, -15, "bold")
        self.font_link = (heading, -14)
        self.font_link_bold = (heading, -14, "bold")
        self.font_tile = (heading, -17, "bold")
        self.font_play = (heading, -17, "bold")
        self.font_headline = (heading, -30, "bold")
        self.font_title = (body, -12, "bold")

    def image(self, name):
        """A cached PhotoImage for ``skin/<name>.png``; None if missing."""
        if name in self._images:
            return self._images[name]
        path = os.path.join(self._directory, name + ".png")
        image = None
        photo = getattr(self._tk, "PhotoImage", None)
        if photo is not None and os.path.isfile(path):
            try:
                image = photo(master=self.root, file=path)
            except Exception:
                image = None
        self._images[name] = image
        return image

    def apply(self):
        """Install the dark theme for every widget created after this call."""
        root = self.root
        options = (
            ("*background", PANEL),
            ("*foreground", TEXT),
            ("*font", self.font_body),
            ("*highlightBackground", PANEL),
            ("*selectBackground", SELECT),
            ("*selectForeground", "#ffffff"),
            ("*disabledForeground", TEXT_DISABLED),
            ("*insertBackground", TEXT),
            ("*Button.background", BUTTON),
            ("*Button.activeBackground", BUTTON_ACTIVE),
            ("*Button.activeForeground", "#ffffff"),
            ("*Button.relief", "flat"),
            ("*Button.borderWidth", 0),
            ("*Button.highlightThickness", 1),
            ("*Button.highlightBackground", LINE),
            ("*Button.padX", 8),
            ("*Button.padY", 3),
            ("*Button.cursor", "hand2"),
            ("*Entry.background", FIELD),
            ("*Entry.relief", "flat"),
            ("*Entry.borderWidth", 3),
            ("*Entry.highlightThickness", 1),
            ("*Entry.highlightBackground", LINE),
            ("*Entry.highlightColor", ACCENT_DARK),
            ("*Entry.readonlyBackground", FIELD),
            ("*Entry.disabledBackground", PANEL),
            ("*Text.background", PANEL_DEEP),
            ("*Text.relief", "flat"),
            ("*Text.highlightThickness", 0),
            ("*Checkbutton.selectColor", FIELD),
            ("*Checkbutton.activeBackground", PANEL),
            ("*Checkbutton.activeForeground", "#ffffff"),
            ("*Radiobutton.selectColor", FIELD),
            ("*Radiobutton.activeBackground", PANEL),
            ("*LabelFrame.foreground", ACCENT),
            ("*LabelFrame.font", self.font_heading),
            ("*LabelFrame.relief", "solid"),
            ("*LabelFrame.borderWidth", 1),
            ("*Listbox.background", FIELD),
            ("*TCombobox*Listbox.background", FIELD),
            ("*TCombobox*Listbox.foreground", TEXT),
            ("*TCombobox*Listbox.selectBackground", SELECT),
            ("*TCombobox*Listbox.font", self.font_body),
        )
        for pattern, value in options:
            root.option_add(pattern, value)
        root.configure(background=PANEL)

        style = self._ttk.Style(root)
        try:
            style.theme_use("clam")
        except Exception:
            pass
        style.configure(".", background=PANEL, foreground=TEXT,
                        fieldbackground=FIELD, bordercolor=LINE,
                        darkcolor=PANEL_DEEP, lightcolor=LINE,
                        troughcolor=PANEL_DEEP, font=self.font_body,
                        selectbackground=SELECT, selectforeground="#ffffff",
                        insertcolor=TEXT)
        style.map(".", foreground=[("disabled", TEXT_DISABLED)])
        style.configure("TCombobox", arrowcolor=TEXT, padding=2,
                        background=BUTTON, bordercolor=LINE,
                        lightcolor=FIELD, darkcolor=FIELD)
        style.map("TCombobox",
                  fieldbackground=[("readonly", FIELD),
                                   ("disabled", PANEL)],
                  foreground=[("disabled", TEXT_DISABLED)],
                  background=[("active", BUTTON_ACTIVE)],
                  arrowcolor=[("disabled", TEXT_DISABLED)])
        style.configure("TNotebook", background=PANEL, borderwidth=1,
                        bordercolor=LINE, lightcolor=PANEL, darkcolor=PANEL,
                        tabmargins=(0, 2, 0, 0))
        style.configure("TNotebook.Tab", background=BUTTON,
                        foreground=TEXT_DIM, padding=(12, 4),
                        font=self.font_link, borderwidth=1,
                        bordercolor=LINE, lightcolor=BUTTON,
                        darkcolor=BUTTON)
        style.map("TNotebook.Tab",
                  background=[("selected", PANEL), ("active", BUTTON_ACTIVE)],
                  lightcolor=[("selected", PANEL)],
                  darkcolor=[("selected", PANEL)],
                  foreground=[("selected", ACCENT), ("active", "#ffffff")],
                  expand=[("selected", (0, 2, 0, 0))])
        style.configure("Vertical.TScrollbar", background=BUTTON,
                        arrowcolor=TEXT)

    def button(self, parent, **options):
        """A flat dark button for panels and dialogs."""
        return self._tk.Button(parent, **options)

    def link(self, parent, background=PANEL, accent=False, **options):
        """A text link drawn as a borderless button."""
        settings = dict(
            relief="flat", borderwidth=0, highlightthickness=0,
            background=background, activebackground=background,
            foreground=ACCENT if accent else TEXT,
            activeforeground=ACCENT, disabledforeground=TEXT_DISABLED,
            font=self.font_link, cursor="hand2", padx=6, pady=0)
        settings.update(options)
        widget = self._tk.Button(parent, **settings)
        normal = settings["foreground"]

        def enter(unused_event=None):
            if str(widget.cget("state")) != "disabled":
                widget.config(foreground=ACCENT)

        def leave(unused_event=None):
            widget.config(foreground=normal)

        widget.bind("<Enter>", enter)
        widget.bind("<Leave>", leave)
        return widget

    def play_button(self, parent, **options):
        """The red start button; its text is still set by the launcher."""
        normal = self.image("play_normal")
        settings = dict(
            relief="flat", borderwidth=0, highlightthickness=0,
            foreground="#ffffff", activeforeground="#ffffff",
            disabledforeground="#9a9288", background=FOOTER,
            activebackground=FOOTER, font=self.font_play, cursor="hand2")
        if normal is not None:
            settings.update(image=normal, compound="center",
                            width=normal.width(), height=normal.height())
        else:
            settings.update(background="#9c1016",
                            activebackground="#c0141c", height=2)
        settings.update(options)
        widget = self._tk.Button(parent, **settings)
        if normal is None:
            return widget
        hover = self.image("play_hover")
        pressed = self.image("play_pressed")
        disabled = self.image("play_disabled")
        state = {"inside": False}

        def refresh(unused_event=None):
            if str(widget.cget("state")) == "disabled":
                widget.config(image=disabled or normal)
            else:
                widget.config(image=hover if state["inside"] else normal)

        def enter(unused_event=None):
            state["inside"] = True
            refresh()

        def leave(unused_event=None):
            state["inside"] = False
            refresh()

        def press(unused_event=None):
            if str(widget.cget("state")) != "disabled":
                widget.config(image=pressed or normal)

        widget.bind("<Enter>", enter)
        widget.bind("<Leave>", leave)
        widget.bind("<ButtonPress-1>", press, "+")
        widget.bind("<ButtonRelease-1>", enter, "+")
        widget.refresh_skin = refresh
        return widget

    def canvas(self, parent, width, height, image_name=None, **options):
        canvas = self._tk.Canvas(
            parent, width=width, height=height, highlightthickness=0,
            borderwidth=0, background=options.pop("background", PANEL),
            **options)
        image = self.image(image_name) if image_name else None
        if image is not None:
            canvas.create_image(0, 0, image=image, anchor="nw")
        return canvas

    def image_hotspot(self, canvas, x, y, name, command, hover_name=None):
        """A clickable image on a canvas that swaps to a hover image."""
        image = self.image(name)
        if image is None:
            return None
        hover = self.image(hover_name or name + "_hover") or image
        tag = "hotspot_%s_%d_%d" % (name, x, y)
        item = canvas.create_image(x, y, image=image, anchor="nw", tags=(tag,))
        canvas.tag_bind(tag, "<Enter>", lambda unused: (
            canvas.itemconfigure(item, image=hover),
            canvas.config(cursor="hand2")))
        canvas.tag_bind(tag, "<Leave>", lambda unused: (
            canvas.itemconfigure(item, image=image),
            canvas.config(cursor="")))
        canvas.tag_bind(tag, "<ButtonRelease-1>", lambda unused: command())
        return tag

    def shadow_text(self, canvas, x, y, text, font, fill=TEXT,
                    anchor="nw", tags=()):
        """Text with a one-pixel drop shadow; returns both item ids."""
        shadow = canvas.create_text(x + 1, y + 2, text=text, font=font,
                                    fill="#000000", anchor=anchor, tags=tags)
        front = canvas.create_text(x, y, text=text, font=font, fill=fill,
                                   anchor=anchor, tags=tags)
        return shadow, front


class Chrome(object):
    """A borderless main window that still behaves like a Windows window.

    Without the system frame Windows would hide the window from the taskbar
    and refuse to minimise it, so the extended window style is repaired with
    the Win32 API, available unchanged on Windows 7.
    """

    GWL_EXSTYLE = -20
    WS_EX_APPWINDOW = 0x00040000
    WS_EX_TOOLWINDOW = 0x00000080
    SW_MINIMIZE = 6

    def __init__(self, root):
        self.root = root
        self.borderless = False
        self._drag = None

    def install(self):
        if os.name != "nt":
            return False
        try:
            self.root.overrideredirect(True)
            self.root.update_idletasks()
            self._show_in_taskbar()
            self.borderless = True
        except Exception:
            self.borderless = False
            try:
                self.root.overrideredirect(False)
            except Exception:
                pass
        return self.borderless

    def _hwnd(self):
        import ctypes

        return ctypes.windll.user32.GetParent(self.root.winfo_id())

    def _show_in_taskbar(self):
        import ctypes

        user32 = ctypes.windll.user32
        hwnd = self._hwnd()
        if not hwnd:
            raise RuntimeError("The launcher window has no native handle.")
        style = user32.GetWindowLongW(hwnd, self.GWL_EXSTYLE)
        style = (style & ~self.WS_EX_TOOLWINDOW) | self.WS_EX_APPWINDOW
        user32.SetWindowLongW(hwnd, self.GWL_EXSTYLE, style)
        # The new style applies only after the window is shown again.
        self.root.withdraw()
        self.root.deiconify()

    def minimize(self):
        if not self.borderless:
            self.root.iconify()
            return
        try:
            import ctypes

            ctypes.windll.user32.ShowWindow(self._hwnd(), self.SW_MINIMIZE)
        except Exception:
            pass

    def bind_drag(self, widget):
        widget.bind("<ButtonPress-1>", self._start_drag, "+")
        widget.bind("<B1-Motion>", self._drag_to, "+")

    def _start_drag(self, event):
        self._drag = (event.x_root - self.root.winfo_x(),
                      event.y_root - self.root.winfo_y())

    def _drag_to(self, event):
        if self._drag is None or not self.borderless:
            return
        self.root.geometry("+%d+%d" % (event.x_root - self._drag[0],
                                       event.y_root - self._drag[1]))

    def center(self, width, height):
        root = self.root
        x = max(0, (root.winfo_screenwidth() - width) // 2)
        y = max(0, (root.winfo_screenheight() - height) // 3)
        root.geometry("%dx%d+%d+%d" % (width, height, x, y))
