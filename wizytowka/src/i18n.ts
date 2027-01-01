const en = {
	tagline: 'Match LED color with currently playing album.',
	aboutHeading: 'About',
	about:
		"Spotiled system features Spotiled ESP32, Spotiled Controller and a mobile app. \
		Mobile app is used to control LEDs. It features predefined animations and auto mode \
		where every time you play a song on Spotify, LED color changes \
		so that it matches this song's album cover.",
	howItWorksHeading: 'How it works',
	videoTitle: 'Video: how Spotiled works',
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
		Aplikacja służy do sterowania ledami. Dostępne są animacje świetlne i tryb automatyczny, \
		w którym, poprzez integrację z\u00A0kontem Spotify użytkownika, kolor ledów dopasowuje się \
		do okładki aktualnie odtwarzanego albumu.',
	howItWorksHeading: 'Jak to działa',
	videoTitle: 'Film: jak działa Spotiled',
	downloadsHeading: 'Do pobrania',
	controllerHeading: 'Pobierz kontroler',
	osy: ['Windowsa', 'macOS', 'Linuksa'],
	appHeading: 'Pobierz aplikację mobilną',
	downloadFor: 'Pobierz na',
};

export function getTranslations(locale: string | undefined) {
	return locale === 'pl' ? pl : en;
}
