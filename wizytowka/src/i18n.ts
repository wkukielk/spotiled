const en = {
	tagline: 'Match LED color with currently playing album.',
	aboutHeading: 'About',
	about:
		"Spotiled system features Spotiled ESP32, Spotiled Controller and a mobile app. \
		Spotiled ESP32 is connected to the LEDs. In manual mode mobile app connects to ESP32 and controls it. \
		In auto mode mobile app connects to the controller which connects to ESP32. \
		Every time you play a song on Spotify, controller tells ESP32 to change \
		LED color so that it matches this song's album cover.",
	howItWorksHeading: 'How it works',
	downloadsHeading: 'Downloads',
	controllerHeading: 'Download controller',
	osy: ['Windows', 'macOS', 'Linux'],
	appHeading: 'Download mobile app',
	downloadFor: 'Download for',
};

// Typed as `typeof en`, so a missing translation is a type error.
const pl: typeof en = {
	tagline: 'Kolor LED-ów dopasowujący się do aktualnie odtwarzanego albumu.',
	aboutHeading: 'O Spotiled',
	about:
		'System składa się ze Spotiled ESP32, Spotiled Controller i aplikacji mobilnej. \
		Spotiled ESP32 jest podłączony do LED-ów. W trybie ręcznym aplikacja mobilna łączy się z ESP32 i nim steruje. \
		W trybie automatycznym aplikacja mobilna łączy się z kontrolerem, \
		a ten łączy się z ESP32. Za każdym razem, gdy włączasz utwór na Spotify, \
		kontroler każe ESP32 zmienić kolor LED-ów na pasujący do okładki albumu.',
	howItWorksHeading: 'Jak to działa',
	downloadsHeading: 'Do pobrania',
	controllerHeading: 'Pobierz kontroler',
	osy: ['Windowsa', 'macOS', 'Linuksa'],
	appHeading: 'Pobierz aplikację mobilną',
	downloadFor: 'Pobierz na',
};

export function getTranslations(locale: string | undefined) {
	return locale === 'pl' ? pl : en;
}
