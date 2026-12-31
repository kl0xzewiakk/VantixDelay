//! The window in Polish. Texts are looked up by their English version; the names of OBS settings are the ones OBS itself uses.

/// The Polish text. `{}` stands for a value, in the same order as in English.
pub fn text(en: &str) -> Option<&'static str> { TEXTS.iter().find(|x| x.0 == en).map(|x| x.1) }

/// Error messages come from the engine in English, with their values already filled in.
pub fn error(en: &str) -> Option<String> {
    ERRORS.iter().find_map(|(e, p)| {
        let (mut rest, mut values) = (en, Vec::new());
        let mut parts = e.split("{}");
        rest = rest.strip_prefix(parts.next()?)?;
        for part in parts {
            let i = if part.is_empty() { rest.len() } else { rest.find(part)? };
            values.push(&rest[..i]);
            rest = &rest[i + part.len()..];
        }
        rest.is_empty().then(|| crate::polish::fill(p, &values))
    })
}

pub fn fill(t: &str, values: &[&str]) -> String {
    let mut v = values.iter();
    t.split("{}").enumerate().map(|(i, s)| if i == 0 { s.to_string() } else { format!("{}{s}", v.next().unwrap_or(&"")) }).collect()
}

const ERRORS: &[(&str, &str)] = &[
    // from the OBS plugin
    ("This platform is set in OBS.", "Tę platformę ustawia się w OBS."),
    ("OBS did not say how it streams.", "OBS nie podał, jak wysyła stream."),
    ("VantixDelay could not open a port on this PC.", "VantixDelay nie mógł otworzyć portu na tym PC."),
    ("No stream key. Paste it in the settings, under Multi-stream.", "Brak klucza. Wklej go w Ustawieniach, w zakładce Multi-stream."),
    ("OBS sends this stream to the VantixDelay app, so use the app. To use this panel, close the app before you stream.", "OBS wysyła ten stream do apki VantixDelay, więc używaj apki. Żeby używać tego panelu, zamknij apkę przed streamem."),
    ("Enhanced Broadcasting goes around VantixDelay, so this stream has no delay. Turn it off in OBS under Settings > Stream.", "Ulepszona transmisja Twitcha omija VantixDelay, więc ten stream nie ma delaya. Wyłącz ją w OBS: Ustawienia > Stream."),
    ("VantixDelay cannot delay this kind of stream. Choose Twitch, YouTube, Kick or another RTMP service in OBS under Settings > Stream.", "VantixDelay nie opóźni takiego streama. Wybierz Twitch, YouTube, Kick albo inny serwis RTMP w OBS: Ustawienia > Stream."),
    ("Choose your platform in OBS under Settings > Stream.", "Wybierz platformę w OBS: Ustawienia > Stream."),
    ("This OBS has no browser source, so the overlay cannot be added.", "Ten OBS nie ma źródła Przeglądarka, więc nie da się dodać overlaya."),
    ("No stream key. Paste your platform key in Setup.", "Brak klucza. Wklej klucz platformy w zakładce Instalacja."),
    ("The limit is {} kb/s, OBS sends {}. Lower it in OBS.", "Limit to {} kb/s, a OBS wysyła {}. Zmniejsz w OBS."),
    ("No delay is prepared. Use arm first.", "Nic nie jest przygotowane. Najpierw użyj ARM."),
    ("The server closed the connection. Check the stream key.", "Serwer zamknął połączenie. Sprawdź klucz strumienia."),
    ("The server dropped the stream. Check bitrate and stream key.", "Serwer przerwał stream. Sprawdź bitrate i klucz."),
    ("The connection was lost. Reconnecting...", "Połączenie zerwane. Łączę ponownie..."),
    ("Connection refused by the server.", "Serwer odrzucił połączenie."),
    ("The server did not respond.", "Serwer nie odpowiada."),
    ("Server not found. Check the URL.", "Nie znaleziono serwera. Sprawdź adres."),
    ("The server does not speak RTMP", "To nie jest serwer RTMP."),
    ("The server rejected the stream key: {}", "Serwer odrzucił klucz strumienia: {}"),
    ("The server rejected the stream key", "Serwer odrzucił klucz strumienia."),
    ("The server stopped the stream: {}", "Serwer zatrzymał stream: {}"),
    ("The server stopped the stream", "Serwer zatrzymał stream."),
    ("The server refused the connection: {}", "Serwer odmówił połączenia: {}"),
    ("The server refused the connection", "Serwer odmówił połączenia."),
    ("Port {} is already used by another program. Close it or change the RTMP port in Settings.", "Port {} jest zajęty przez inny program. Zamknij go albo zmień port RTMP w Ustawieniach."),
    ("Port {} is already used by another program. Change the control port in Settings.", "Port {} jest zajęty przez inny program. Zmień port sterowania w Ustawieniach."),
    ("The server URL must look like rtmp://host/app or rtmps://host/app.", "Adres serwera musi wyglądać tak: rtmp://host/app albo rtmps://host/app."),
    ("The server URL is missing its app name, for example /app or /live2.", "W adresie serwera brakuje końcówki, na przykład /app albo /live2."),
    ("That URL points back to VantixDelay itself.", "Ten adres prowadzi z powrotem do VantixDelay."),
    ("Set a server URL for {} before turning it on.", "Najpierw wpisz adres serwera: {}."),
    ("That value is too long.", "Ta wartość jest za długa."),
    ("You can have at most 12 destinations.", "Możesz dodać najwyżej 12 platform."),
    ("The RTMP port and the control port must be different.", "Port RTMP i port sterowania muszą być różne."),
    ("{} must be a number from {} to {}.", "{}: wpisz liczbę od {} do {}."),
    ("Cannot save {}: {}", "Nie można zapisać {}: {}"),
    ("Close OBS first, then try again.", "Najpierw zamknij OBS, potem spróbuj ponownie."),
    ("OBS settings were not found. Start OBS once first.", "Nie znaleziono ustawień OBS. Uruchom najpierw raz OBS."),
];

const TEXTS: &[(&str, &str)] = &[
    ("Dashboard", "Panel"),
    ("Setup", "Instalacja"),
    ("Help", "Pomoc"),
    ("Settings", "Ustawienia"),
    ("LIVE", "LIVE"),
    ("-{}S DELAY", "-{}S DELAY"),
    ("-{}S DELAY in 12s", "-{}S DELAY in 12s"),
    ("Disable Delay", "Wyłącz delay"),
    ("Enable Delay", "Włącz delay"),
    ("Ready. Nothing changes for viewers until you press GO.", "Gotowy. Widzowie nic nie zauważą, dopóki nie klikniesz GO."),
    ("Drag the line to prepare a delay", "Przeciągnij linię, żeby przygotować delay"),
    ("Connecting", "Łączenie"),
    ("Error", "Błąd"),
    ("Off", "Wyłączony"),
    ("Waiting for stream", "Czeka na stream"),
    ("Language", "Język"),
    ("Buffer", "Bufor"),
    ("Instant", "Natychmiast"),
    ("Instant always keeps the last seconds ready. Overlay starts when you ask.", "Natychmiast zawsze ma gotowe ostatnie sekundy. Overlay zbiera je na żądanie."),
    ("OBS sends a keyframe every {}s, platforms want 2s. Set Keyframe Interval to 2 s in OBS, under Output.", "OBS wysyła klatkę kluczową co {} s, a platformy chcą co 2 s. Ustaw odstęp klatek kluczowych na 2 s w OBS, w Wyjściu."),
    ("Just press Start Streaming in OBS.", "Po prostu rozpocznij transmisję w OBS."),
    ("Paste the stream key", "Wklej klucz strumienia"),
    ("Applies after OBS restarts.", "Zadziała po ponownym uruchomieniu OBS."),
    ("Set in OBS", "Ustawione w OBS"),
    ("Add to the current scene", "Dodaj do obecnej sceny"),
    ("The overlay is in your scene.", "Overlay jest już na scenie."),
    ("Version {} is installed. It starts the next time you open OBS.", "Wersja {} jest zainstalowana. Ruszy przy następnym otwarciu OBS."),
    ("Hotkeys", "Skróty klawiszowe"),
    ("In OBS: Settings > Hotkeys, search for VantixDelay.", "W OBS: Ustawienia > Skróty klawiszowe, wpisz VantixDelay."),
    ("The delayed part still plays out for viewers, then the stream ends. Keep OBS open until then. Go back to live first to end right away.", "Widzowie dostaną jeszcze opóźnioną końcówkę i dopiero wtedy stream się skończy. Do tego czasu nie zamykaj OBS. Żeby skończyć od razu, najpierw wróć na żywo."),
    ("ARM", "ARM"),
    ("Cancel", "Anuluj"),
    ("GO: back to live", "GO: na żywo"),
    ("Ready in {}s", "Gotowy za {} s"),
    ("ARM prepares a delay first. You apply it later with GO.", "ARM tylko przygotowuje delay, a GO go włącza."),
    ("{}s delay starts in {}s", "Delay {} s włączy się za {} s"),
    ("Switching at the next keyframe", "Przełączam przy najbliższej klatce kluczowej"),
    ("Viewers see you live", "Widzowie oglądają na żywo"),
    ("Viewers are behind you by", "Widzowie są za Tobą o"),
    ("The next stream starts with a delay of", "Następny stream zacznie się z opóźnieniem"),
    ("Ready for your next stream", "Gotowy na następny stream"),
    ("OBS now", "OBS teraz"),
    ("Viewers", "Widzowie"),
    ("What does ARM do?", "Co robi ARM?"),
    ("It prepares a delay while viewers keep seeing the same thing. The buffer fills in the background, and GO applies the delay at the next keyframe. You can prepare going back to live the same way.", "Przygotowuje delay, a widzowie dalej widzą to samo. Bufor zbiera się w tle, a GO włącza delay przy najbliższej klatce kluczowej. Tak samo możesz przygotować powrót na żywo."),
    ("Prepare 30 seconds without applying", "Przygotuj 30 sekund bez włączania"),
    ("Apply the prepared delay", "Włącz przygotowany delay"),
    ("OBS sends {} kb/s, Kick allows {} and cuts the stream. Lower the bitrate in OBS.", "OBS wysyła {} kb/s, a Kick przyjmuje do {} i przerywa stream. Zmniejsz bitrate w OBS."),
    ("OBS sends a keyframe every {}s, platforms want 2s. Click to see how to fix it.", "OBS wysyła klatkę kluczową co {} s, a powinien co 2 s. Kliknij, żeby zobaczyć, jak to zmienić."),
    ("Waiting for OBS. See Setup if this is your first time.", "Czekam na OBS. Pierwszy raz? Zajrzyj do zakładki Instalacja."),
    ("VantixDelay adds {}s to your normal {}s of stream lag.", "VantixDelay dodaje {} s do Twojego zwykłego opóźnienia ({} s)."),
    ("Send one OBS stream to several platforms. Delay changes apply to all of them, or keep one always live.", "Wysyłaj jeden stream z OBS na kilka platform. Zmiana opóźnienia działa na wszystkich, ale możesz też zostawić którąś zawsze na żywo."),
    ("Remove {} and its saved stream key?", "Usunąć {} razem z zapisanym kluczem?"),
    ("On", "Wł."),
    ("Use delay", "Opóźnienie"),
    ("Paste the server URL (rtmp:// or rtmps://)", "Wklej adres serwera (rtmp:// lub rtmps://)"),
    ("Uses the stream key from OBS", "Używa klucza z OBS"),
    ("Stream key", "Klucz strumienia"),
    ("Use OBS key instead", "Użyj klucza z OBS"),
    ("Add a platform", "Dodaj platformę"),
    ("Show your delay on stream. Changes appear in OBS right away.", "Pokaż opóźnienie na streamie. Zmiany widać w OBS od razu."),
    ("Size", "Rozmiar"),
    ("Color", "Kolor"),
    ("Style", "Styl"),
    ("Position", "Pozycja"),
    ("Options", "Opcje"),
    ("Corner radius", "Zaokrąglenie"),
    ("Background opacity", "Krycie tła"),
    ("Preview", "Podgląd"),
    ("Clean", "Czysty"),
    ("Light", "Jasny"),
    ("Outline", "Obrys"),
    ("Side bar", "Pasek"),
    ("Dark Glass", "Ciemne szkło"),
    ("Light Glass", "Jasne szkło"),
    ("Top left", "Lewa góra"),
    ("Top center", "Środek góra"),
    ("Top right", "Prawa góra"),
    ("Bottom left", "Lewy dół"),
    ("Bottom center", "Środek dół"),
    ("Bottom right", "Prawy dół"),
    ("Always visible", "Zawsze widoczny"),
    ("Announce changes", "Zapowiadaj zmiany"),
    ("Icon", "Ikona"),
    ("Simple dot", "Zwykła kropka"),
    ("Icon color matches text", "Ikona w kolorze tekstu"),
    ("Hide while live", "Ukryj bez opóźnienia"),
    ("Live stays green", "LIVE zawsze zielone"),
    ("Soft motion", "Płynne animacje"),
    ("Delayed", "Opóźniony"),
    ("Adding Delay", "Dodawanie"),
    ("Live", "Na żywo"),
    ("Show in OBS without a stream", "Pokaż w OBS bez streama"),
    ("Show in OBS: off while streaming", "Pokaż w OBS: nie podczas streama"),
    ("Overlay URL: add it in OBS as a Browser Source, 1920 x 1080", "Adres overlaya: dodaj w OBS jako źródło Przeglądarka, 1920 x 1080"),
    ("Control panel: add in OBS under Docks > Custom Browser Docks", "Panel sterowania: dodaj w OBS w menu Panele > Panele przeglądarki"),
    ("The preview only works while no stream is running.", "Podgląd działa tylko wtedy, gdy nie streamujesz."),
    ("One file adds VantixDelay buttons to your Stream Deck.", "Jeden plik dodaje przyciski VantixDelay do Twojego Stream Decka."),
    ("Stream Deck plugin", "Wtyczka Stream Deck"),
    ("Delay on/off, Set, Arm, GO, Add seconds, Back to live", "Delay wł./wył., ustaw, ARM, GO, dodaj sekundy, na żywo"),
    ("Download plugin", "Pobierz wtyczkę"),
    ("Saved in Downloads. Double-click it on the PC where the Stream Deck software is installed.", "Zapisano w Pobranych. Kliknij plik dwukrotnie na komputerze z programem Stream Deck."),
    ("Saved in Downloads. Confirm the installation in Stream Deck, then drag the buttons onto your keys.", "Zapisano w Pobranych. Potwierdź instalację w Stream Decku i przeciągnij przyciski na klawisze."),
    ("Could not save the file in Downloads.", "Nie udało się zapisać pliku w Pobranych."),
    ("The on/off button shows your current delay. Download the file, open it, and Stream Deck installs it.", "Przycisk wł./wył. pokazuje obecne opóźnienie. Pobierz plik i otwórz go, a Stream Deck go zainstaluje."),
    ("Without the plugin", "Bez wtyczki"),
    ("Add a System > Open action in Stream Deck and paste one of these. Copying includes the full path.", "Dodaj w Stream Decku akcję System > Otwórz i wklej jedną z tych komend. Kopiuje się razem z pełną ścieżką."),
    ("Toggle delay", "Włącz / wyłącz delay"),
    ("Back to live", "Powrót na żywo"),
    ("Set 30 seconds (change the number to taste)", "Ustaw 30 sekund (możesz zmienić liczbę)"),
    ("Add 5 seconds", "Dodaj 5 sekund"),
    ("Another program already uses one of these shortcuts.", "Inny program używa już jednego z tych skrótów."),
    ("Ctrl+Alt+D: delay on/off or GO. Ctrl+Alt+R: ARM or cancel. Ctrl+Alt+B: back to live.", "Ctrl+Alt+D: delay wł./wył. albo GO. Ctrl+Alt+R: ARM albo anuluj. Ctrl+Alt+B: na żywo."),
    ("Global hotkeys", "Globalne skróty klawiszowe"),
    ("You only do this once.", "Robisz to tylko raz."),
    ("1. Point OBS at VantixDelay", "1. Połącz OBS z VantixDelay"),
    ("In OBS open Settings > Stream, set Service to Custom, and copy in this server and key.", "W OBS otwórz Ustawienia > Transmisja, jako serwis wybierz Własny i wklej ten serwer i klucz."),
    ("Server", "Serwer"),
    ("2. Paste your {} stream key", "2. Wklej swój klucz strumienia: {}"),
    ("Saved and encrypted on this PC. Click the box to replace it.", "Zapisany i zaszyfrowany na tym komputerze. Kliknij pole, żeby go zmienić."),
    ("VantixDelay needs your real key to send the stream on. It is encrypted and stays on this PC.", "VantixDelay potrzebuje Twojego prawdziwego klucza, żeby wysłać stream dalej. Klucz jest zaszyfrowany i zostaje na tym komputerze."),
    ("Get my Twitch key", "Pobierz klucz z Twitcha"),
    ("Click to paste your stream key", "Kliknij, żeby wkleić klucz"),
    ("Stream key saved", "Klucz zapisany"),
    ("3. Other platforms (optional)", "3. Inne platformy (opcjonalnie)"),
    ("For YouTube, Kick or TikTok, open Multi-stream and paste their server URL and key.", "Dla YouTube, Kicka lub TikToka otwórz Multi-stream i wklej ich adres serwera i klucz."),
    ("4. Set a keyframe interval of 2 seconds", "4. Ustaw klatki kluczowe co 2 sekundy"),
    ("In OBS open Settings > Output, set Output Mode to Advanced, and on the Streaming tab set Keyframe Interval to 2 s. Advanced has its own settings, so choose your encoder and bitrate there again.", "W OBS otwórz Ustawienia > Wyjście, zmień Tryb wyjścia na Zaawansowane i w zakładce Transmisja ustaw odstęp klatek kluczowych na 2 s. Ten tryb ma własne ustawienia, więc wybierz tam od nowa enkoder i bitrate."),
    ("Simple mode has no such setting, and with a custom server OBS then uses about 4 s at 60 fps. Twitch can show that as unstable, and a delay takes longer to switch.", "Tryb Proste nie ma tej opcji, a przy własnym serwerze OBS używa wtedy ok. 4 s przy 60 kl./s. Twitch może to pokazywać jako niestabilny stream, a delay przełącza się wolniej."),
    ("Now: a keyframe every {}s. Stop the stream to change it.", "Teraz: klatka kluczowa co {} s. Zatrzymaj stream, żeby to zmienić."),
    ("5. Go live as usual", "5. Streamuj jak zwykle"),
    ("Keep VantixDelay open while you stream. When you turn a delay on, viewers see the last seconds again. When you turn it off, they skip ahead to live.", "Nie zamykaj VantixDelay podczas streama. Gdy włączysz delay, widzowie zobaczą ostatnie sekundy jeszcze raz. Gdy go wyłączysz, przeskoczą na żywo."),
    ("Optional: music live, but not in the Twitch VOD", "Opcjonalnie: muzyka na żywo, ale nie w VOD na Twitchu"),
    ("Twitch mutes copyrighted music in VODs. OBS can send Twitch a second sound track without the music, only for the VOD. Viewers still hear everything live.", "Twitch wycisza w VOD muzykę chronioną prawem autorskim. OBS może wysłać drugą ścieżkę dźwięku bez muzyki, tylko do VOD. Na żywo widzowie nadal słyszą wszystko."),
    ("Working: OBS is sending the VOD track.", "Działa: OBS wysyła ścieżkę VOD."),
    ("Unlocked in OBS. Now follow the steps below.", "Odblokowane w OBS. Teraz wykonaj kroki poniżej."),
    ("Unlock it in OBS (close OBS first)", "Odblokuj w OBS (najpierw zamknij OBS)"),
    ("In OBS open Settings > Output, set Output Mode to Advanced, and on the Streaming tab tick Twitch VOD Track and choose 2.", "W OBS otwórz Ustawienia > Wyjście, zmień Tryb wyjścia na Zaawansowane, a w zakładce Transmisja zaznacz Ścieżka Twitch VOD i wybierz 2."),
    ("Then open Advanced Audio Properties in the Audio Mixer. Untick track 2 for your music only. Everything else keeps tracks 1 and 2.", "Potem w Mikserze dźwięku otwórz Zaawansowane ustawienia dźwięku. Odznacz ścieżkę 2 tylko przy muzyce. Reszta ma zostać na ścieżkach 1 i 2."),
    ("Unlocked. Start OBS and follow the steps.", "Odblokowane. Uruchom OBS i wykonaj kroki."),
    ("Short answers to the usual questions.", "Krótkie odpowiedzi na częste pytania."),
    ("What is the difference between the two modes?", "Czym różnią się te dwa tryby?"),
    ("Instant mode always keeps the last seconds ready, so a delay starts right away. Overlay mode only starts buffering when you ask, so it uses less memory but you stay live until the buffer is full.", "Tryb natychmiastowy zawsze trzyma ostatnie sekundy w pogotowiu, więc delay włącza się od razu. Tryb overlay zaczyna zbierać dopiero, gdy włączysz delay: zużywa mniej pamięci, ale do zapełnienia bufora zostajesz na żywo."),
    ("Can I start a stream with the delay already on?", "Czy mogę zacząć stream z włączonym opóźnieniem?"),
    ("Yes. Set the delay before you press Start Streaming in OBS. Your channel goes live once the delay has passed, so nothing is shown early.", "Tak. Ustaw delay, zanim włączysz stream w OBS. Kanał ruszy, gdy opóźnienie minie, więc nic nie pokaże się za wcześnie."),
    ("What happens when I stop streaming?", "Co się dzieje, gdy kończę stream?"),
    ("The delayed part still plays out for viewers, then the stream ends. Go back to live first to end right away.", "Widzowie dostaną jeszcze opóźnioną końcówkę i dopiero wtedy stream się skończy. Żeby skończyć od razu, najpierw wróć na żywo."),
    ("Where are my stream keys?", "Gdzie są moje klucze?"),
    ("On this PC only, encrypted for your Windows account. They are sent only to the platform they belong to.", "Tylko na tym komputerze, zaszyfrowane dla Twojego konta Windows. Trafiają wyłącznie do platformy, do której należą."),
    ("Open on GitHub", "Otwórz na GitHubie"),
    ("Enter a number.", "Wpisz liczbę."),
    ("Checking...", "Sprawdzam..."),
    ("You have the newest version.", "Masz najnowszą wersję."),
    ("Version {} is available.", "Dostępna jest wersja {}."),
    ("Version {} installs when no stream is running and no delay is set.", "Wersja {} zainstaluje się, gdy nie będzie streama ani ustawionego opóźnienia."),
    ("Installing version {}...", "Instaluję wersję {}..."),
    ("The update did not work. Check your internet connection and try again.", "Aktualizacja się nie udała. Sprawdź internet i spróbuj ponownie."),
    ("Installed version: ", "Zainstalowana wersja: "),
    ("Update to {}", "Zaktualizuj do {}"),
    ("Check for updates", "Sprawdź aktualizacje"),
    ("Updates", "Aktualizacje"),
    ("Changes are saved right away.", "Zmiany zapisują się od razu."),
    ("Applies after VantixDelay restarts.", "Zadziała po ponownym uruchomieniu VantixDelay."),
    ("Your normal stream lag, in seconds", "Zwykłe opóźnienie Twojego streama, w sekundach"),
    ("How far behind viewers are with no delay (0 to 60). The delay you pick then includes it.", "Ile sekund za Tobą są widzowie bez delaya (0 do 60). Wybrany delay już to wlicza."),
    ("Instant buffer, in seconds", "Bufor natychmiastowy, w sekundach"),
    ("The longest delay you can switch on without waiting (5 to 600).", "Najdłuższy delay, który włączysz bez czekania (5 do 600)."),
    ("Start with Windows", "Uruchamiaj razem z Windowsem"),
    ("VantixDelay waits in the notification area, ready for OBS.", "VantixDelay czeka w zasobniku obok zegara, gotowy na OBS."),
    ("Windows did not accept the change.", "Windows nie przyjął tej zmiany."),
    ("Keep running when the window is closed", "Działaj dalej po zamknięciu okna"),
    ("VantixDelay stays in the notification area.", "VantixDelay zostaje w zasobniku obok zegara."),
    ("Update automatically", "Aktualizuj automatycznie"),
    ("New versions install by themselves, never while you are streaming.", "Nowe wersje instalują się same, nigdy podczas streama."),
    ("RTMP port", "Port RTMP"),
    ("Control port, for the overlay, dock and CLI", "Port sterowania dla overlaya, panelu i CLI"),
    ("Memory ", "Pamięć "),
    ("CPU time ", "Czas procesora "),
    ("Updated to version ", "Zaktualizowano do wersji "),
    ("Open VantixDelay", "Otwórz VantixDelay"),
    ("Quit", "Zakończ"),
    ("Copied", "Skopiowano"),
    ("The clipboard is busy. Try again.", "Schowek jest zajęty. Spróbuj ponownie."),
    ("You are streaming. Closing VantixDelay ends the stream. Close it anyway?", "Trwa stream. Zamknięcie VantixDelay go zakończy. Zamknąć mimo to?"),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn values_are_kept() {
        assert_eq!(error("The limit is 8000 kb/s, OBS sends 10100. Lower it in OBS.").unwrap(), "Limit to 8000 kb/s, a OBS wysyła 10100. Zmniejsz w OBS.");
        assert_eq!(error("The server rejected the stream key: bad key").unwrap(), "Serwer odrzucił klucz strumienia: bad key");
        assert_eq!(error("something new"), None);
        for (e, p) in TEXTS { assert_eq!(e.matches("{}").count(), p.matches("{}").count(), "{e}"); }
    }

    /// Every text the window asks for has a Polish version. New ones without it are found here.
    #[test]
    fn nothing_is_left_in_english() {
        let mut n = 0;
        for src in [include_str!("pages.rs"), include_str!("ui.rs")] {
            for (i, _) in src.match_indices(".t(\"").chain(src.match_indices(".tf(\"")) {
                let s = &src[i..];
                let s = &s[s.find('"').unwrap() + 1..];
                let en = &s[..s.find('"').unwrap()];
                assert!(text(en).is_some(), "no Polish for: {en}");
                n += 1;
            }
        }
        assert!(n > 100, "{n}");
    }
}
