# -*- coding: utf-8 -*-
"""The Russian tables cover every translated string and keep placeholders."""

import ast
import os
import re
import unittest
from unittest import mock

import bot_lineup_ui
import i18n
import i18n_ru
import vehicle_armor_viewer
import vehicle_editor_ui
import wot_launcher

_PLACEHOLDER = re.compile(r"%(?:\([^)]*\))?[-#0 +]*\d*(?:\.\d+)?[sdifr%x]")
_LAUNCHER_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def _placeholders(text):
    return [value for value in _PLACEHOLDER.findall(text) if value != "%%"]


def _translated_literals(filename, method_names):
    """Every string literal passed straight to one of ``method_names``."""
    path = os.path.join(_LAUNCHER_ROOT, filename)
    with open(path, encoding="utf-8") as stream:
        tree = ast.parse(stream.read())
    found = set()
    for node in ast.walk(tree):
        if not isinstance(node, ast.Call) or not node.args:
            continue
        function = node.func
        name = (function.attr if isinstance(function, ast.Attribute)
                else getattr(function, "id", ""))
        if name not in method_names:
            continue
        try:
            value = ast.literal_eval(node.args[0])
        except ValueError:
            continue
        if isinstance(value, str):
            found.add(value)
    return found


class RussianCoverageTest(unittest.TestCase):
    def assert_covers(self, source_keys, table):
        missing = sorted(set(source_keys) - set(table))
        self.assertEqual([], missing)

    def assert_placeholders(self, table):
        for english, russian in table.items():
            self.assertEqual(
                _placeholders(english), _placeholders(russian), english)

    def test_launcher_strings_are_all_translated(self):
        keys = set(wot_launcher._CHINESE)
        keys |= _translated_literals("wot_launcher.py", {"_t"})
        keys |= set(wot_launcher._BALANCE_LABELS.values())
        keys.add(wot_launcher._SHOP_HELP)
        # Both Chinese and Russian drop the English plural suffix of these
        # two log lines; they are never formatted through the table.
        plural = {key for key in keys if "member%s" in key}
        self.assert_covers(keys, i18n_ru.LAUNCHER)
        self.assert_placeholders(dict(
            (key, value) for key, value in i18n_ru.LAUNCHER.items()
            if key not in plural))

    def test_editor_and_viewer_strings_are_all_translated(self):
        self.assert_covers(vehicle_editor_ui._CHINESE, i18n_ru.EDITOR)
        self.assert_covers(
            vehicle_editor_ui._CATEGORY_CHINESE, i18n_ru.EDITOR_CATEGORY)
        self.assert_covers(
            vehicle_editor_ui._VEHICLE_CLASS_CHINESE,
            i18n_ru.EDITOR_VEHICLE_CLASS)
        self.assert_covers(
            vehicle_editor_ui._FIELD_CHINESE, i18n_ru.EDITOR_FIELD)
        self.assert_covers(
            vehicle_editor_ui._PACKED_TYPE_CHINESE,
            i18n_ru.EDITOR_PACKED_TYPE)
        self.assertEqual(
            [source for source, unused in vehicle_editor_ui._CONSTRAINT_CHINESE],
            [source for source, unused in i18n_ru.EDITOR_CONSTRAINT])
        self.assert_covers(vehicle_armor_viewer._ZH, i18n_ru.ARMOR)
        for table in (i18n_ru.EDITOR, i18n_ru.ARMOR, i18n_ru.BOT_LINEUP):
            self.assert_placeholders(table)

    def test_bot_lineup_strings_are_all_translated(self):
        keys = _translated_literals("bot_lineup_ui.py", {"_t"})
        keys |= set(label for unused, label in bot_lineup_ui.SKILL_CHOICES)
        self.assert_covers(keys, i18n_ru.BOT_LINEUP)


class RussianLanguageTest(unittest.TestCase):
    def test_russian_locales_and_windows_ui_select_russian(self):
        for value in ("ru", "ru-RU", "ru_RU.UTF-8", "Russian_Russia.1251"):
            self.assertEqual(
                i18n.LANGUAGE_RUSSIAN, i18n.language_for_locale(value))
        self.assertEqual(
            i18n.LANGUAGE_RUSSIAN, i18n.resolve_language(i18n.LANGUAGE_RUSSIAN))
        self.assertEqual(
            i18n.LANGUAGE_RUSSIAN,
            i18n.language_for_choice(
                i18n.choice_for_language(i18n.LANGUAGE_RUSSIAN)))

        class Kernel32(object):
            @staticmethod
            def GetUserDefaultUILanguage():
                return 0x0419

        windll = mock.Mock(kernel32=Kernel32())
        with mock.patch("ctypes.windll", windll, create=True):
            self.assertEqual(
                i18n.LANGUAGE_RUSSIAN, i18n._windows_ui_language())

    def test_bot_lineup_skill_labels_round_trip_in_russian(self):
        window = bot_lineup_ui.BotLineupEditorWindow.__new__(
            bot_lineup_ui.BotLineupEditorWindow)
        window._language = i18n.LANGUAGE_RUSSIAN
        window._skill_choices = tuple(
            (value, window._t(label))
            for value, label in bot_lineup_ui.SKILL_CHOICES)
        self.assertEqual("Ветеран", window._skill_text("veteran"))
        self.assertEqual("Как в комнате", window._skill_text(None))


if __name__ == "__main__":
    unittest.main()
