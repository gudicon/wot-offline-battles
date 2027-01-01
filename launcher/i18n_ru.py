# -*- coding: utf-8 -*-
"""Russian text for the launcher, its editors and the armor viewer.

Every table is keyed by the exact English source string, the same way the
Chinese tables are. Format placeholders keep their order and type.
"""

from __future__ import annotations

# The main launcher window, its dialogs and the messages it logs.
LAUNCHER = {
    "%s - tier %d": "%s — уровень %d",
    "%s - tier %d (%s)": "%s — уровень %d (%s)",
    "%s - tier %d - %d gold": "%s — уровень %d — %d золота",
    "%s - tier %d - %d gold (%s)": "%s — уровень %d — %d золота (%s)",
    "%s was not found in this folder.": "В этой папке не найден %s.",
    "0xC0000135: a required DLL could not be loaded. Verify the game files "
    "and install the DirectX 9 June 2010 runtime and Visual C++ x86 runtime. "
    "The exit code alone does not identify the missing DLL.":
        "0xC0000135: не удалось загрузить нужную DLL. Проверьте файлы игры "
        "и установите DirectX 9 (June 2010) и Visual C++ x86. По одному коду "
        "выхода нельзя понять, какой именно DLL не хватает.",
    "A balance must be a whole number.": "Баланс должен быть целым числом.",
    "Account": "Аккаунт",
    "Activity log": "Журнал",
    "Add a gold or reward vehicle to this save for free. It arrives on the "
    "next game startup. Owned or queued vehicles cannot be added twice. "
    "Close the game before adding vehicles.":
        "Бесплатно добавьте в это сохранение премиум или наградную технику. "
        "Она появится при следующем запуске игры. Уже имеющуюся или "
        "ожидающую технику повторно добавить нельзя. Перед добавлением "
        "закройте игру.",
    "Add to garage": "Добавить в ангар",
    "Added %s to the queue. It arrives on the next game startup.":
        "%s добавлен в очередь. Появится при следующем запуске игры.",
    "All": "Все",
    "Apply": "Применить",
    "Back up save": "Резервная копия сохранения",
    "Back up save...": "Резервная копия...",
    "Backed up save '%s' to %s (%d file(s)).":
        "Сохранение «%s» скопировано в %s (файлов: %d).",
    "Balances saved, but the earnings multiplier could not be saved: %s":
        "Баланс сохранён, но множитель дохода сохранить не удалось: %s",
    "Balances saved: %s": "Баланс сохранён: %s",
    "Bot lineup profile": "Профиль состава ботов",
    "Bought %s. It arrives the next time the game starts this save.":
        "Куплено: %s. Появится при следующем запуске игры с этим "
        "сохранением.",
    "Browse...": "Обзор...",
    "Buy vehicle": "Купить технику",
    "Clean normal client preferences?": "Сбросить настройки обычного клиента?",
    "Close": "Закрыть",
    "Close game": "Закрыть игру",
    "Collect a report if the game crashes":
        "Собирать отчёт при вылете игры",
    "Collect full-memory crash dumps (very large files)":
        "Собирать полные дампы памяти (очень большие файлы)",
    "New battle server (no hidden game client)":
        "Новый сервер боёв (без скрытого клиента игры)",
    "Could not create the error report: %s":
        "Не удалось создать отчёт об ошибке: %s",
    "Could not delete the declined crash report: %s":
        "Не удалось удалить отклонённый отчёт о вылете: %s",
    "Could not select the report in Windows Explorer: %s":
        "Не удалось показать отчёт в Проводнике: %s",
    "Create error report...": "Создать отчёт об ошибке...",
    "Created error report: %s": "Отчёт об ошибке создан: %s",
    "Credits": "Кредиты",
    "Customize save...": "Настроить сохранение...",
    "Customize save: %s": "Настройка сохранения: %s",
    "Default save": "Основное сохранение",
    "Delete Bot lineup profile '%s'?": "Удалить профиль состава ботов «%s»?",
    "Delete Bot lineup profile...": "Удалить профиль состава...",
    "Delete Bot lineup profile?": "Удалить профиль состава ботов?",
    "Delete profile '%s' and all of its saved vehicle edits?":
        "Удалить профиль «%s» и все сохранённые в нём правки техники?",
    "Delete save '%s'? Its garage, crew, account settings and battle "
    "results are removed permanently.":
        "Удалить сохранение «%s»? Его ангар, экипажи, настройки аккаунта и "
        "итоги боёв будут удалены безвозвратно.",
    "Delete save...": "Удалить сохранение...",
    "Delete save?": "Удалить сохранение?",
    "Delete selected profile...": "Удалить выбранный профиль...",
    "Delete vehicle profile?": "Удалить профиль техники?",
    "Downloading ProcDump from Microsoft...":
        "Загрузка ProcDump с сайта Microsoft...",
    "Each save keeps its own garage, crew, account settings and battle "
    "results. The selected save is the one the game starts with. Back up a "
    "save to a ZIP file, or open its folder and copy the files out yourself.":
        "У каждого сохранения свой ангар, экипажи, настройки аккаунта и "
        "итоги боёв. Игра запускается с выбранным сохранением. Сохранение "
        "можно скопировать в ZIP-архив или открыть его папку и скопировать "
        "файлы вручную.",
    "Earnings multiplier": "Множитель дохода",
    "Earnings multiplier saved: %sx": "Множитель дохода сохранён: x%s",
    "Edit Bot lineup...": "Изменить состав ботов...",
    "Edit selected profile...": "Изменить выбранный профиль...",
    "Edit this save's balances and battle earnings. Before the first game, "
    "these are its starting funds. Close the game before editing.":
        "Баланс и доход за бой для этого сохранения. До первой игры это "
        "стартовые средства. Перед изменением закройте игру.",
    "Enable crash diagnostics?": "Включить диагностику вылетов?",
    "Error report ready": "Отчёт об ошибке готов",
    "Every vehicle this client prices in gold, including the reward tanks "
    "the game's own shop never sold. A bought vehicle arrives the next time "
    "the game starts this save. Close the game before buying.":
        "Вся техника, у которой в этом клиенте есть цена в золоте, включая "
        "наградные танки, которых не было во внутриигровом магазине. "
        "Купленная техника появится при следующем запуске игры с этим "
        "сохранением. Перед покупкой закройте игру.",
    "Exact lineup": "Состав ботов",
    "Free experience": "Свободный опыт",
    "Fully unlocked": "Всё открыто",
    "Game client": "Клиент игры",
    "Game folder": "Папка игры",
    "Garage vehicles": "Техника в ангар",
    "Gold": "Золото",
    "Gold and reward vehicle": "Премиум и наградная техника",
    "Gold vehicle": "Премиум техника",
    "Heavy tank": "Тяжёлый танк",
    "Included files: %s": "Включённые файлы: %s",
    "Installed the host vehicle data profile '%s' (%d package member%s); "
    "original data is restored after this session.":
        "Установлен профиль техники хоста «%s» (элементов пакета: %d); "
        "исходные данные вернутся после этого сеанса.",
    "Join network battle": "В сетевой бой",
    "Language": "Язык",
    "Light tank": "Лёгкий танк",
    "Medium tank": "Средний танк",
    "Missing logs from this session: %s": "Нет логов этого сеанса: %s",
    "Nation": "Нация",
    "New Bot lineup profile": "Новый профиль состава ботов",
    "New Bot lineup profile...": "Новый профиль состава...",
    "New account": "Новый аккаунт",
    "New profile...": "Новый профиль...",
    "New save": "Новое сохранение",
    "New save...": "Новое сохранение...",
    "New vehicle profile": "Новый профиль техники",
    "No launcher game session is available to report yet.":
        "Пока нет игрового сеанса, о котором можно составить отчёт.",
    "Normal client stuck loading? Clean preferences...":
        "Обычный клиент зависает при загрузке? Сбросить настройки...",
    "Not run in this session: %s": "Не запускалось в этом сеансе: %s",
    "OFFLINE BATTLES WITH BOTS": "ОФЛАЙН-БОИ С БОТАМИ",
    "Online": "Онлайн",
    "Open save folder": "Открыть папку сохранений",
    "Opened the save folder: %s": "Открыта папка сохранений: %s",
    "Player name": "Ник игрока",
    "Please send this ZIP file to the author to report the problem:\n\n%s":
        "Отправьте этот ZIP-файл автору, чтобы сообщить о проблеме:\n\n%s",
    "ProcDump could not be enabled: %s": "Не удалось включить ProcDump: %s",
    "ProcDump was downloaded and crash dumps are enabled.":
        "ProcDump загружен, сбор дампов при вылете включён.",
    "Profile name:": "Название профиля:",
    "Reload": "Обновить",
    "Rename save": "Переименовать сохранение",
    "Rename save...": "Переименовать...",
    "Repair": "Ремонт",
    "Repair startup (keep saved data)":
        "Починить запуск (данные сохраняются)",
    "Replace the contents of save '%s' with the backup of '%s'? The files "
    "being replaced are kept in a pre-restore folder inside the save.":
        "Заменить содержимое сохранения «%s» резервной копией «%s»? "
        "Заменяемые файлы останутся в папке pre-restore внутри сохранения.",
    "Report game crash?": "Сообщить о вылете игры?",
    "Reset all offline data...": "Сбросить все офлайн-данные...",
    "Reset all offline data?": "Сбросить все офлайн-данные?",
    "Restore save": "Восстановить сохранение",
    "Restore save...": "Восстановить...",
    "Restore save?": "Восстановить сохранение?",
    "Restored %d file(s) into save '%s'.":
        "Восстановлено файлов: %d в сохранение «%s».",
    "SPG": "САУ",
    "Save": "Сохранение",
    "Save backup": "Резервная копия",
    "Save changes": "Сохранить изменения",
    "Save name:": "Название сохранения:",
    "Save type": "Тип сохранения",
    "Saves": "Сохранения",
    "Select a vehicle to buy.": "Выберите технику для покупки.",
    "Select the World of Tanks folder": "Выберите папку World of Tanks",
    "Select the folder that contains %s.": "Выберите папку, где лежит %s.",
    "Server address": "Адрес сервера",
    "Settings": "Настройки",
    "Shop": "Магазин",
    "Single player": "Одиночный бой",
    "Single player and LAN rooms": "Одиночная игра и бои по сети",
    "Start '%s' as a new World of Tanks account?\n\nYes: the tier 1 starter "
    "tanks, 100000 credits and an empty tech tree. Everything else is "
    "researched and bought in the garage.\n\nNo: every vehicle, module and "
    "consumable is already owned.":
        "Начать «%s» как новый аккаунт World of Tanks?\n\nДа: стартовые "
        "танки 1 уровня, 100000 кредитов и неисследованное дерево. Всё "
        "остальное исследуется и покупается в ангаре.\n\nНет: вся техника, "
        "модули и расходники уже есть.",
    "Start LAN room": "Открыть сетевую комнату",
    "Start server": "Запустить сервер",
    "Start single-player battle": "В бой!",
    "Start this save in the game once before changing its balances.":
        "Сначала один раз запустите игру с этим сохранением, потом меняйте "
        "баланс.",
    "Stop LAN room": "Закрыть сетевую комнату",
    "Stop server": "Остановить сервер",
    "Tank destroyer": "ПТ-САУ",
    "Test connection": "Проверить",
    "The LAN room is pinned to the vehicle profile '%s'. Stop the LAN room "
    "and start it again after changing the vehicle profile.":
        "Сетевая комната закреплена за профилем техники «%s». После смены "
        "профиля закройте комнату и откройте её снова.",
    "The LAN room pins vehicle profile '%s' (%d package member%s); joiners "
    "receive it automatically.":
        "Сетевая комната закрепила профиль техники «%s» (элементов пакета: "
        "%d); подключившиеся получат его автоматически.",
    "The LAN room runs original vehicle data, but a vehicle profile is "
    "active locally. Stop the LAN room or select 'Original vehicle values', "
    "then start again.":
        "Сетевая комната использует исходные данные техники, а у вас "
        "включён профиль техники. Закройте комнату или выберите «Original "
        "vehicle values» и начните заново.",
    "The LAN room runs original vehicle data; no vehicle profile is shared.":
        "Сетевая комната использует исходные данные техники; профиль "
        "техники не передаётся.",
    "The backup could not be read: %s":
        "Не удалось прочитать резервную копию: %s",
    "The balances could not be read: %s": "Не удалось прочитать баланс: %s",
    "The balances could not be saved: %s": "Не удалось сохранить баланс: %s",
    "The earnings multiplier could not be saved: %s":
        "Не удалось сохранить множитель дохода: %s",
    "The earnings multiplier must be a number.":
        "Множитель дохода должен быть числом.",
    "The earnings multiplier must be between %s and %s.":
        "Множитель дохода должен быть от %s до %s.",
    "The files that were replaced were kept in %s.":
        "Заменённые файлы сохранены в %s.",
    "The game closed unexpectedly and an error report is ready. Choose Yes "
    "to select the ZIP in Windows Explorer; choosing No deletes it.":
        "Игра неожиданно закрылась, отчёт об ошибке готов. «Да» — показать "
        "ZIP в Проводнике; «Нет» — удалить его.",
    "The gold vehicles could not be listed: %s":
        "Не удалось получить список премиум техники: %s",
    "The host runs original vehicle data; no vehicle profile is shared.":
        "Хост использует исходные данные техники; профиль техники не "
        "передаётся.",
    "The host runs original vehicle data; the selected vehicle profile was "
    "ignored.":
        "Хост использует исходные данные техники; выбранный профиль техники "
        "не применён.",
    "The host vehicle data could not be fetched: %s":
        "Не удалось получить данные техники хоста: %s",
    "The host vehicle data could not be installed: %s":
        "Не удалось установить данные техники хоста: %s",
    "The latest diagnostic session boundary is unreadable.":
        "Не удалось прочитать границу последнего диагностического сеанса.",
    "The latest game session has not produced any diagnostic logs yet. No "
    "earlier session was included.":
        "Последний игровой сеанс ещё не записал диагностических логов. "
        "Более ранние сеансы не включены.",
    "The launcher starts everything that a battle needs.":
        "Лаунчер сам запускает всё, что нужно для боя.",
    "The local vehicle data could not be verified: %s":
        "Не удалось проверить локальные данные техники: %s",
    "The local vehicle profile could not be removed: %s":
        "Не удалось удалить локальный профиль техники: %s",
    "The running LAN room keeps the vehicle data it pinned at room start.":
        "Открытая сетевая комната использует данные техники, закреплённые "
        "при её открытии.",
    "The running LAN room keeps the vehicle data it pinned at room start; "
    "the selected profile applies when the room restarts.":
        "Открытая сетевая комната использует данные техники, закреплённые "
        "при её открытии; выбранный профиль применится после перезапуска "
        "комнаты.",
    "The save could not be backed up: %s":
        "Не удалось создать резервную копию: %s",
    "The save could not be restored: %s":
        "Не удалось восстановить сохранение: %s",
    "The save folder could not be opened: %s":
        "Не удалось открыть папку сохранений: %s",
    "The vehicle could not be added: %s": "Не удалось добавить технику: %s",
    "The vehicle could not be bought: %s": "Не удалось купить технику: %s",
    "These are the selected save's balances. Gold cannot be earned offline, "
    "so this is where a save gets it. Close the game before changing them.":
        "Это баланс выбранного сохранения. Золото офлайн не заработать, "
        "поэтому оно задаётся здесь. Перед изменением закройте игру.",
    "This client version is not supported.":
        "Эта версия клиента не поддерживается.",
    "This deletes this mod's saved address, account settings, garage "
    "fittings, post-battle results, configuration, and isolated client "
    "graphics/input preferences. Other mods and the normal World of Tanks "
    "profile are kept. Continue?":
        "Будут удалены сохранённый адрес, настройки аккаунта, оборудование "
        "в ангаре, итоги боёв, конфигурация и отдельные настройки графики "
        "и управления этого мода. Другие моды и обычный профиль World of "
        "Tanks останутся. Продолжить?",
    "This moves the normal World of Tanks preferences.xml aside as a backup. "
    "Graphics, window, and input settings will reset the next time the "
    "normal client starts. Offline saved data is not changed. Continue?":
        "Файл preferences.xml обычного World of Tanks будет отложен как "
        "резервная копия. При следующем запуске обычного клиента настройки "
        "графики, окна и управления сбросятся. Офлайн-сохранения не "
        "изменятся. Продолжить?",
    "This save does not yet list the vehicles it owns. Start the game once "
    "on it and the shop can sell to it again.":
        "В этом сохранении ещё нет списка техники. Один раз запустите игру "
        "с ним, и магазин снова заработает.",
    "This server does not share vehicle data; original vehicle values stay "
    "active.":
        "Этот сервер не передаёт данные техники; действуют исходные "
        "значения.",
    "This server does not share vehicle data; the selected vehicle profile "
    "was ignored.":
        "Этот сервер не передаёт данные техники; выбранный профиль техники "
        "не применён.",
    "To generate debugging information when the game crashes, the launcher "
    "needs to download Microsoft Sysinternals ProcDump from Microsoft's "
    "official site and accept its license terms at %s. Download and enable "
    "it?":
        "Чтобы собирать отладочные данные при вылете игры, лаунчеру нужно "
        "скачать Microsoft Sysinternals ProcDump с официального сайта "
        "Microsoft и принять его лицензию (%s). Скачать и включить?",
    "To host: start the server, then join the game. Other players use a LAN "
    "address shown in the log.":
        "Чтобы стать хостом: откройте комнату, затем зайдите в бой. Другие "
        "игроки подключаются по сетевому адресу из журнала.",
    "Vehicle data profile": "Профиль техники",
    "Vehicle modifier": "Тюнинг техники",
    "Vehicle profiles are available for the 0.9.22 client.":
        "Профили техники доступны для клиента 0.9.22.",
    "Vehicle type": "Тип техники",
    "World of Tanks %s found. Starting the game installs the mod.":
        "Найден World of Tanks %s. Мод установится при запуске игры.",
    "World of Tanks %s ready. Starting the game updates the mod.":
        "World of Tanks %s готов. Мод обновится при запуске игры.",
    "Your vehicle data matches the room profile '%s'.":
        "Ваши данные техники совпадают с профилем комнаты «%s».",
    "Your vehicle data matches the room.":
        "Ваши данные техники совпадают с комнатой.",
    "another save": "другое сохранение",
    "bought": "куплено",
    "china": "Китай",
    "czech": "Чехословакия",
    "france": "Франция",
    "germany": "Германия",
    "italy": "Италия",
    "japan": "Япония",
    "owned": "есть",
    "poland": "Польша",
    "queued": "в очереди",
    "sweden": "Швеция",
    "uk": "Великобритания",
    "usa": "США",
    "ussr": "СССР",
}

FREE_NOTICE_TITLE = "Бесплатный мод"
FREE_NOTICE = (
    "Этот офлайн-мод распространяется бесплатно, перепродажа запрещена. "
    "Если вы за него заплатили, верните деньги и пожалуйтесь на продавца.")
DISTRIBUTION_NOTICE = (
    "Мод бесплатный, с открытым кодом. Продажа — без ведома автора. "
    "Только для личного использования.")

# vehicle_editor_ui.py
EDITOR = {
    "0.9.22 vehicle profile: %s": "Профиль техники 0.9.22: %s",
    "Editing profile '%s'. Choose a nation and vehicle, then a category and "
    "field. Changes are saved outside res_mods and are materialized while "
    "this profile runs in single player or is pinned by a LAN room you "
    "host. Shared guns, engines and other components show every vehicle "
    "they affect. IDs, resource paths, topology and unknown fields remain "
    "locked.":
        "Редактирование профиля «%s». Выберите нацию и технику, затем "
        "категорию и параметр. Изменения хранятся вне res_mods и "
        "применяются, пока профиль используется в одиночной игре или "
        "закреплён в вашей сетевой комнате. Для общих орудий, двигателей и "
        "других модулей показана вся техника, на которую они влияют. ID, "
        "пути к ресурсам, структура и неизвестные поля не редактируются.",
    "Nation": "Нация",
    "Only nations found in the original vehicle definitions.":
        "Только нации из исходных данных техники.",
    "Type": "Тип",
    "Tier": "Уровень",
    "All": "Все",
    "Narrow the vehicle list to one original vehicle class or tier.":
        "Сузьте список до одного класса или уровня техники.",
    "Vehicle": "Техника",
    "Type to search the vehicles left by these filters, then choose one or "
    "press Enter.":
        "Начните вводить название для поиска по отфильтрованной технике, "
        "затем выберите машину или нажмите Enter.",
    "Category": "Категория",
    "Only categories with an existing safe field are shown.":
        "Показаны только категории с безопасными для правки полями.",
    "Field": "Параметр",
    "The exact package member and field path stay internal.":
        "Точный элемент пакета и путь к полю скрыты.",
    "Impact": "Влияние",
    "Original value": "Исходное значение",
    "Current value": "Текущее значение",
    "Packed type": "Тип данных",
    "Constraint": "Ограничение",
    "Technical source": "Технический источник",
    "Profile file": "Файл профиля",
    "Replacement value": "Новое значение",
    "Save field to profile": "Сохранить в профиль",
    "Clear all edits in this profile...": "Сбросить все правки профиля...",
    "Exclude edited vehicles from automatic Bots (exact lineup overrides)":
        "Не давать изменённую технику автоматическим ботам (точный состав "
        "важнее)",
    "Bot exclusion option saved.": "Настройка исключения для ботов сохранена.",
    "Choose a vehicle field.": "Выберите параметр техники.",
    "Choose one listed vehicle field.": "Выберите параметр из списка.",
    "Field is safe to edit.": "Параметр можно безопасно менять.",
    "Validation error": "Ошибка проверки",
    "No supported vehicles were found in scripts.pkg.":
        "В scripts.pkg не найдено поддерживаемой техники.",
    "The selected nation has no supported vehicles.":
        "У выбранной нации нет поддерживаемой техники.",
    "No vehicles match the selected nation, type and tier.":
        "Нет техники с такой нацией, типом и уровнем.",
    "Choose one listed vehicle.": "Выберите технику из списка.",
    "No vehicles match this search.": "По этому запросу техники нет.",
    "Choose a matching vehicle or press Enter to load the first result.":
        "Выберите подходящую технику или нажмите Enter, чтобы открыть "
        "первую найденную.",
    "This vehicle has no existing fields in the safe allowlist.":
        "У этой техники нет параметров из списка безопасных.",
    "This category has no existing fields in the safe allowlist.":
        "В этой категории нет параметров из списка безопасных.",
    "The original topology produced ambiguous field labels.":
        "Исходная структура дала неоднозначные названия параметров.",
    "Profile edit saved and reparsed successfully.":
        "Правка сохранена в профиль и успешно проверена.",
    "Clear this vehicle profile?": "Сбросить этот профиль техники?",
    "Remove every saved vehicle edit from profile '%s'? The profile itself "
    "will remain.":
        "Удалить все сохранённые правки техники из профиля «%s»? Сам "
        "профиль останется.",
    "Profile clearing was cancelled.": "Сброс профиля отменён.",
    "Close World of Tanks before changing vehicle data.":
        "Закройте World of Tanks перед изменением данных техники.",
}

EDITOR_CATEGORY = {
    "Vehicle": "Техника",
    "Chassis": "Ходовая",
    "Turret": "Башня",
    "Engine": "Двигатель",
    "Fuel tank": "Топливный бак",
    "Gun": "Орудие",
    "Radio": "Радиостанция",
    "Shell": "Снаряд",
}

EDITOR_VEHICLE_CLASS = {
    "Light tank": "Лёгкий танк",
    "Medium tank": "Средний танк",
    "Heavy tank": "Тяжёлый танк",
    "Tank destroyer": "ПТ-САУ",
    "SPG": "САУ",
}

EDITOR_FIELD = {
    "Speed limits": "Ограничения скорости",
    "Forward speed": "Скорость вперёд",
    "Reverse speed": "Скорость назад",
    "Hull": "Корпус",
    "Ammo rack": "Боеукладка",
    "Engine health": "Прочность двигателя",
    "Fuel tank health": "Прочность топливного бака",
    "Radio health": "Прочность радиостанции",
    "Observation device": "Приборы наблюдения",
    "Turret traverse": "Поворотный механизм башни",
    "Weight": "Масса",
    "Load limit": "Грузоподъёмность",
    "Maximum health": "Максимальная прочность",
    "Repair threshold": "Порог ремонта",
    "Power": "Мощность",
    "Traverse speed": "Скорость поворота",
    "Gun elevation limits": "Углы вертикальной наводки",
    "Hull traverse speed (deg/s)": "Скорость поворота корпуса (град/с)",
    "Gun elevation speed (deg/s)":
        "Скорость вертикальной наводки (град/с)",
    "Turret traverse speed (deg/s)": "Скорость поворота башни (град/с)",
    "Ground resistance (hard, medium, soft; lower is better)":
        "Сопротивление грунта (твёрдый, средний, мягкий; меньше — лучше)",
    "Depression curve": "Кривая склонения",
    "Elevation curve": "Кривая возвышения",
    "Horizontal traverse limits": "Углы горизонтальной наводки",
    "Hull aiming": "Наведение корпусом",
    "Suspension pitch limits": "Пределы наклона подвески",
    "Minimum pitch": "Минимальный наклон",
    "Maximum pitch": "Максимальный наклон",
    "Travel mode": "Походный режим",
    "Siege mode": "Осадный режим",
    "Reload time": "Время перезарядки",
    "Magazine firing rate (higher is a shorter reload)":
        "Темп стрельбы магазина (больше — быстрее)",
    "Magazine": "Магазин",
    "Rounds per magazine": "Снарядов в магазине",
    "Aiming time": "Время сведения",
    "Ammunition capacity": "Боекомплект",
    "Base accuracy": "Разброс",
    "Dispersion factors": "Коэффициенты разброса",
    "Hull movement dispersion": "Разброс при движении",
    "Hull rotation dispersion": "Разброс при повороте корпуса",
    "Turret rotation dispersion": "Разброс при повороте башни",
    "Firing dispersion": "Разброс после выстрела",
    "View range": "Обзор",
    "Firing camouflage factor": "Маскировка при выстреле",
    "Camouflage": "Маскировка",
    "Moving camouflage": "Маскировка в движении",
    "Stationary camouflage": "Маскировка на месте",
    "Shell": "Снаряд",
    "Projectile speed": "Скорость снаряда",
    "Maximum distance": "Максимальная дальность",
    "Gravity": "Гравитация",
    "Penetration": "Бронепробитие",
    "Caliber": "Калибр",
    "Damage": "Урон",
    "Vehicle damage": "Урон по технике",
    "Module damage": "Урон по модулям",
    "Explosion radius": "Радиус разрыва",
}

EDITOR_ARMOR_THICKNESS = "Толщина брони (%s)"

EDITOR_PACKED_TYPE = {
    "string": "строка",
    "integer": "целое число",
    "vector": "вектор",
    "boolean": "логическое",
    "compressed-string": "сжатая строка",
    "unknown": "неизвестно",
}

EDITOR_CONSTRAINT = (
    ("stock parser requires a positive number",
     "игра принимает только положительное число"),
    ("stock parser requires a non-negative number",
     "игра принимает только неотрицательное число"),
    ("ammunition capacity must be a non-negative integer",
     "боекомплект должен быть неотрицательным целым числом"),
    ("magazine capacity must be a positive integer",
     "ёмкость магазина должна быть положительным целым числом"),
    ("ground resistance must contain exactly three positive finite numbers "
     "in hard / medium / soft order; lower is better",
     "сопротивление грунта — ровно три положительных числа в порядке "
     "твёрдый / средний / мягкий; меньше — лучше"),
    ("device maximum health must be at least one",
     "максимальная прочность модуля должна быть не меньше единицы"),
    ("regeneration health must be non-negative and no greater than "
     "maxHealth",
     "порог ремонта должен быть неотрицательным и не больше maxHealth"),
    ("penetration must contain exactly two positive finite numbers; the "
     "first value must be no less than the second",
     "бронепробитие — ровно два положительных числа; первое не меньше "
     "второго"),
    ("angle may be one finite degree value or a complete 0..1 piecewise "
     "curve; every angle must be between -90 and 90 degrees",
     "угол — одно значение в градусах или полная кусочная кривая 0..1; "
     "каждый угол от -90 до 90 градусов"),
    ("horizontal traverse must contain exactly two finite degree values "
     "between -180 and 180; minimum must not exceed maximum",
     "горизонтальная наводка — ровно два значения в градусах от -180 до "
     "180; минимум не больше максимума"),
    ("pitch angle must be finite and between -90 and 90 degrees",
     "угол наклона должен быть от -90 до 90 градусов"),
    ("; finite value ", "; конечное значение "),
)

# The scope line under a vehicle field, filled by the editor.
EDITOR_SCOPE_SHARED = "Общий модуль «%s» %s; влияет на %d машин(ы) нации %s: %s"
EDITOR_SCOPE_ALL_MODES = (
    "Хранится в походном и осадном режимах %s; одна правка меняет оба.")
EDITOR_SCOPE_TRAVEL = "Только в походном режиме %s."
EDITOR_SCOPE_SIEGE = "Только в осадном режиме %s."
EDITOR_SCOPE_VEHICLE = "Только у %s; влияет лишь на эту машину."
EDITOR_SCOPE_HEALTH = (
    " Боевая прочность — это сумма максимальной прочности корпуса и "
    "установленной башни.")
EDITOR_CONFLICT = "Конфликт: "
EDITOR_CLEARED = "Из профиля «%s» удалены правки элементов пакета: %d."

# vehicle_armor_viewer.py
ARMOR = {
    "3D armor viewer": "3D-просмотр брони",
    "Drag to orbit · wheel to zoom · click armor to select its field":
        "Тяните — вращение · колесо — масштаб · щелчок по броне — выбрать "
        "её параметр",
    "Loading stock collision model...": "Загрузка модели столкновений...",
    "No armor field selected": "Параметр брони не выбран",
    "Selected: %s · %s mm": "Выбрано: %s · %s мм",
    "Selected: %s · %s mm · no surface in this collision model":
        "Выбрано: %s · %s мм · в этой модели нет такой поверхности",
    "Material %s has no editable thickness field.":
        "У материала %s нет редактируемой толщины.",
    "Armor model unavailable: %s": "Модель брони недоступна: %s",
    "Reset view": "Сбросить вид",
    "Nominal thickness (mm)": "Номинальная толщина (мм)",
    "Unmapped": "Не привязано",
    "Click an armor surface or choose an armor field.":
        "Щёлкните по поверхности брони или выберите параметр брони.",
}

# bot_lineup_ui.py
BOT_LINEUP = {
    "Exact Bot lineup: %s": "Точный состав ботов: %s",
    "Choose a nation, vehicle and skill level for any Bot slot. Anything "
    "left empty continues to use the waiting-room presets, and a human in a "
    "slot simply leaves that saved Bot choice unused.":
        "Выберите нацию, технику и уровень мастерства для любого места "
        "бота. Пустые места берутся из настроек комнаты ожидания, а если "
        "место занял живой игрок, сохранённый выбор для бота не "
        "используется.",
    "Team 1 Bot": "Бот команды 1",
    "Team 2 Bot": "Бот команды 2",
    "Nation": "Нация",
    "Vehicle": "Техника",
    "Skill": "Мастерство",
    "Loading original vehicle list…": "Загрузка списка техники…",
    "Clear all saved slots": "Очистить все места",
    "Close": "Закрыть",
    "Could not read the original vehicle list: %s":
        "Не удалось прочитать список техники: %s",
    "Saved slots override the generated Bot lineup for this battle.":
        "Сохранённые места заменяют автоматический состав ботов.",
    "Saved Team %d Bot %d: %s, %s": "Сохранено: команда %d, бот %d: %s, %s",
    "All saved Bot slots were cleared.": "Все сохранённые места очищены.",
    "Room preset": "Как в комнате",
    "Rookie": "Новичок",
    "Regular": "Обычный",
    "Veteran": "Ветеран",
    "Elite": "Элита",
    "generated vehicle": "автоматическая техника",
}
