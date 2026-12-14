#import <AppKit/AppKit.h>
#include <stdbool.h>
#include <stdint.h>

typedef void (*BananaMenuPost)(uint32_t, int);
static NSString *title(const char *text, size_t length) {
    return [[NSString alloc] initWithBytes:text length:length encoding:NSUTF8StringEncoding];
}

@interface BananaGameMenus : NSObject {
  @public
    uint32_t type;
    BananaMenuPost post;
    NSMutableArray<NSMenuItem *> *groups;
    NSMutableDictionary<NSNumber *, NSMenuItem *> *items;
    NSMenuItem *appQuit;
    NSMenuItem *appAbout;
    NSMenuItem *appSettings;
    SEL oldSettingsAction;
    __weak id oldSettingsTarget;
    NSInteger settingsID;
    SEL oldQuitAction;
    SEL oldAboutAction;
    __weak id oldQuitTarget;
    __weak id oldAboutTarget;
    NSInteger quitID;
    NSInteger aboutID;
}
- (void)selectGameItem:(NSMenuItem *)sender;
@end

@implementation BananaGameMenus
- (void)selectGameItem:(NSMenuItem *)sender {
    // SDL already delivers unmodified and Option function keys to the game.
    // Keep keyboard navigation (Return on a selected item) and mouse actions.
    NSEvent *event = NSApp.currentEvent;
    if (event.type == NSEventTypeKeyDown &&
        !(sender.keyEquivalentModifierMask & NSEventModifierFlagCommand) && sender.keyEquivalent.length &&
        [event.charactersIgnoringModifiers.lowercaseString isEqual:sender.keyEquivalent.lowercaseString])
        return;
    NSInteger action = sender == appQuit       ? quitID
                       : sender == appAbout    ? aboutID
                       : sender == appSettings ? settingsID
                                               : sender.tag;
    if (action > 0)
        post(type, (int)action);
}
- (BOOL)validateMenuItem:(NSMenuItem *)item {
    if (item == appSettings)
        return items[@(settingsID)].enabled;
    if (item == appAbout)
        return items[@(aboutID)].enabled;
    if (item == appQuit)
        return items[@(quitID)].enabled;
    return item.enabled;
}
@end

void *banana_menus_attach(uint32_t type, BananaMenuPost post) {
    if (!NSThread.isMainThread || !NSApp.mainMenu || !post)
        return NULL;
    BananaGameMenus *menus = [BananaGameMenus new];
    menus->type = type;
    menus->post = post;
    menus->groups = [NSMutableArray new];
    menus->items = [NSMutableDictionary new];
    NSMenu *main = NSApp.mainMenu;
    for (NSMenuItem *item in main.itemArray.firstObject.submenu.itemArray) {
        if (item.action == @selector(terminate:)) {
            menus->appQuit = item;
            menus->oldQuitTarget = item.target;
            menus->oldQuitAction = item.action;
            item.target = menus;
            item.action = @selector(selectGameItem:);
        } else if ([item.keyEquivalent isEqualToString:@","] && !item.action) {
            menus->appSettings = item;
            menus->oldSettingsTarget = item.target;
            menus->oldSettingsAction = item.action;
            item.target = menus;
            item.action = @selector(selectGameItem:);
        } else if (item.action == @selector(orderFrontStandardAboutPanel:)) {
            menus->appAbout = item;
            menus->oldAboutTarget = item.target;
            menus->oldAboutAction = item.action;
            item.target = menus;
            item.action = @selector(selectGameItem:);
        }
    }
    for (NSInteger i = 0; i < 3; i++) {
        NSMenuItem *group = [[NSMenuItem alloc] initWithTitle:@"" action:NULL keyEquivalent:@""];
        group.submenu = [[NSMenu alloc] initWithTitle:@""];
        group.submenu.autoenablesItems = NO;
        [main insertItem:group atIndex:MIN(i + 1, main.numberOfItems)];
        [menus->groups addObject:group];
    }
    return (__bridge_retained void *)menus;
}
// SDL supplies an English application menu and Window menu. Keep the existing
// items, key equivalents and AppKit responders, including its dynamic window list.
static void localizeStandardMenus(BananaGameMenus *menus, NSString *language) {
    static const struct MenuLabels {
        NSString *code, *about, *settings, *quit, *hide, *hideOthers, *showAll, *services;
        NSString *window, *close, *minimize, *zoom, *front, *fullScreen;
    } translations[] = {
        { @"en", @"About %@", @"Settings…", @"Quit %@", @"Hide %@", @"Hide Others", @"Show All", @"Services",
          @"Window", @"Close", @"Minimize", @"Zoom", @"Bring All to Front", @"Toggle Full Screen" },
        { @"fr", @"À propos de %@", @"Réglages…", @"Quitter %@", @"Masquer %@", @"Masquer les autres",
          @"Tout afficher", @"Services", @"Fenêtre", @"Fermer", @"Minimiser", @"Réduire/agrandir",
          @"Tout ramener au premier plan", @"Basculer en plein écran" },
        { @"es", @"Acerca de %@", @"Ajustes…", @"Salir de %@", @"Ocultar %@", @"Ocultar otras apps",
          @"Mostrar todo", @"Servicios", @"Ventana", @"Cerrar", @"Minimizar", @"Zoom",
          @"Traer todo al frente", @"Pantalla completa" },
        { @"de", @"Über %@", @"Einstellungen…", @"%@ beenden", @"%@ ausblenden", @"Andere ausblenden",
          @"Alle einblenden", @"Dienste", @"Fenster", @"Schließen", @"Im Dock ablegen", @"Zoomen",
          @"Alle nach vorne bringen", @"Vollbild umschalten" },
        { @"it", @"Informazioni su %@", @"Impostazioni…", @"Esci da %@", @"Nascondi %@", @"Nascondi altre",
          @"Mostra tutte", @"Servizi", @"Finestra", @"Chiudi", @"Contrai", @"Ridimensiona",
          @"Porta tutto in primo piano", @"A tutto schermo" },
        { @"nl", @"Over %@", @"Instellingen…", @"Stop %@", @"Verberg %@", @"Verberg andere", @"Toon alles",
          @"Voorzieningen", @"Venster", @"Sluit", @"Minimaliseer", @"Vergroot/verklein",
          @"Alles op voorgrond", @"Schermvullend" },
        { @"pt-BR", @"Sobre o %@", @"Ajustes…", @"Encerrar %@", @"Ocultar %@", @"Ocultar Outros",
          @"Mostrar Tudo", @"Serviços", @"Janela", @"Fechar", @"Minimizar", @"Zoom",
          @"Trazer Todas para a Frente", @"Tela Cheia" },
        { @"pt-PT", @"Acerca do %@", @"Definições…", @"Sair do %@", @"Ocultar o %@", @"Ocultar outras aplicações",
          @"Mostrar tudo", @"Serviços", @"Janela", @"Fechar", @"Minimizar", @"Aumentar/reduzir",
          @"Passar tudo para a frente", @"Ecrã completo" },
        { @"ru", @"О приложении %@", @"Настройки…", @"Завершить %@", @"Скрыть %@", @"Скрыть остальные",
          @"Показать все", @"Службы", @"Окно", @"Закрыть", @"Свернуть", @"Изменить масштаб",
          @"Все окна — на передний план", @"На весь экран" },
        { @"ja", @"%@について", @"設定…", @"%@を終了", @"%@を非表示", @"ほかを非表示", @"すべてを表示",
          @"サービス", @"ウインドウ", @"閉じる", @"しまう", @"拡大/縮小", @"すべてを手前に移動", @"フルスクリーン" },
        { @"ko", @"%@에 관하여", @"설정…", @"%@ 종료", @"%@ 가리기", @"기타 가리기", @"모두 보기", @"서비스",
          @"윈도우", @"닫기", @"최소화", @"확대/축소", @"모두 앞으로 가져오기", @"전체 화면" },
        { @"zh-Hans", @"关于%@", @"设置…", @"退出%@", @"隐藏%@", @"隐藏其他", @"全部显示", @"服务",
          @"窗口", @"关闭", @"最小化", @"缩放", @"前置全部窗口", @"全屏幕" },
        { @"zh-Hant", @"關於%@", @"設定⋯", @"結束%@", @"隱藏%@", @"隱藏其他", @"顯示全部", @"服務",
          @"視窗", @"關閉", @"縮到最小", @"縮放", @"將此程式所有視窗移至最前", @"全螢幕" },
    };
    const size_t count = sizeof(translations) / sizeof(translations[0]);
    const struct MenuLabels *labels = &translations[0]; // English fallback
    for (size_t i = 0; i < count; i++) {
        if ([language isEqualToString:translations[i].code]) {
            labels = &translations[i];
            break;
        }
    }
    NSString *name = [NSBundle.mainBundle objectForInfoDictionaryKey:@"CFBundleDisplayName"]
                  ?: [NSBundle.mainBundle objectForInfoDictionaryKey:@"CFBundleName"]
                  ?: NSProcessInfo.processInfo.processName;
    menus->appAbout.title = [labels->about stringByReplacingOccurrencesOfString:@"%@" withString:name];
    menus->appSettings.title = labels->settings;
    menus->appQuit.title = [labels->quit stringByReplacingOccurrencesOfString:@"%@" withString:name];
    for (NSMenuItem *item in NSApp.mainMenu.itemArray.firstObject.submenu.itemArray) {
        if (item.action == @selector(hide:))
            item.title = [labels->hide stringByReplacingOccurrencesOfString:@"%@" withString:name];
        else if (item.action == @selector(hideOtherApplications:))
            item.title = labels->hideOthers;
        else if (item.action == @selector(unhideAllApplications:))
            item.title = labels->showAll;
        else if (item.submenu && item.submenu == NSApp.servicesMenu) {
            item.title = labels->services;
            item.submenu.title = item.title;
        }
    }

    NSMenu *windows = NSApp.windowsMenu;
    if (!windows)
        return;
    for (NSMenuItem *group in NSApp.mainMenu.itemArray) {
        if (group.submenu == windows)
            group.title = labels->window;
    }
    windows.title = labels->window;
    for (NSMenuItem *item in windows.itemArray) {
        if (item.action == @selector(performClose:))
            item.title = labels->close;
        else if (item.action == @selector(performMiniaturize:))
            item.title = labels->minimize;
        else if (item.action == @selector(performZoom:))
            item.title = labels->zoom;
        else if (item.action == @selector(arrangeInFront:))
            item.title = labels->front;
        else if (item.action == @selector(toggleFullScreen:)) {
            // Only rename SDL's toggle. AppKit also manages dynamic Enter/Exit Full Screen items.
            for (size_t i = 0; i < count; i++) {
                if ([item.title isEqualToString:translations[i].fullScreen]) {
                    item.title = labels->fullScreen;
                    break;
                }
            }
        }
    }
}
void banana_menus_clear(void *ctx, const char *code, size_t length) {
    BananaGameMenus *menus = (__bridge BananaGameMenus *)ctx;
    localizeStandardMenus(menus, title(code, length));
    for (NSMenuItem *group in menus->groups)
        [group.submenu removeAllItems];
    [menus->items removeAllObjects];
}
void banana_menus_group(void *ctx, int group, const char *text, size_t len) {
    BananaGameMenus *menus = (__bridge BananaGameMenus *)ctx;
    NSMenuItem *entry = menus->groups[group];
    entry.title = title(text, len);
    entry.submenu.title = entry.title;
}
void banana_menus_add(void *ctx, int group, int code, const char *text, size_t len, uint16_t key,
                      uint32_t modifiers) {
    BananaGameMenus *menus = (__bridge BananaGameMenus *)ctx;
    NSMenu *menu = menus->groups[group].submenu;
    if (code == 0) {
        [menu addItem:NSMenuItem.separatorItem];
        return;
    }
    NSString *equivalent = key ? [NSString stringWithCharacters:&key length:1] : @"";
    NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:title(text, len)
                                                  action:@selector(selectGameItem:)
                                           keyEquivalent:equivalent];
    item.keyEquivalentModifierMask = modifiers;
    item.target = menus;
    item.tag = code;
    [menu addItem:item];
    menus->items[@(code)] = item;
}
void banana_menus_state(void *ctx, int code, bool enabled, bool checked) {
    BananaGameMenus *menus = (__bridge BananaGameMenus *)ctx;
    NSMenuItem *item = menus->items[@(code)];
    item.enabled = enabled;
    item.state = checked ? NSControlStateValueOn : NSControlStateValueOff;
    if (code == menus->quitID)
        menus->appQuit.enabled = enabled;
    if (code == menus->aboutID)
        menus->appAbout.enabled = enabled;
    if (code == menus->settingsID)
        menus->appSettings.enabled = enabled;
}
void banana_menus_aliases(void *ctx, int quit, int about, int settings) {
    BananaGameMenus *menus = (__bridge BananaGameMenus *)ctx;
    menus->quitID = quit;
    menus->aboutID = about;
    menus->settingsID = settings;
}
void banana_menus_detach(void *ctx) {
    BananaGameMenus *menus = (__bridge_transfer BananaGameMenus *)ctx;
    for (NSMenuItem *group in menus->groups)
        [group.menu removeItem:group];
    if (menus->appQuit.target == menus) {
        menus->appQuit.target = menus->oldQuitTarget;
        menus->appQuit.action = menus->oldQuitAction;
    }
    if (menus->appSettings.target == menus) {
        menus->appSettings.target = menus->oldSettingsTarget;
        menus->appSettings.action = menus->oldSettingsAction;
    }
    if (menus->appAbout.target == menus) {
        menus->appAbout.target = menus->oldAboutTarget;
        menus->appAbout.action = menus->oldAboutAction;
    }
}
