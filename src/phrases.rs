//! A little humour while the system updates. Each language has its own collection: these jokes do
//! not survive a literal translation.

use crate::i18n::{Lang, lang};

const EN: [&str; 48] = [
    "There's no place like 127.0.0.1",
    "sudo make me a sandwich",
    "It works on my machine. Ship it.",
    "Have you tried turning it off and on again?",
    "There's no place like ~",
    "chmod 777 your problems away (don't actually do this)",
    "BTW, I use Arch.",
    "I use Arch btw. Oh wait, you already knew that.",
    "AUR: where packages go to compile forever",
    "Arch: because life is too short for Ubuntu",
    "CachyOS: Arch for people who value their time",
    "pacman -Syu: the Russian roulette of rolling releases",
    "Another day without breaking the system. Impressive.",
    "Your system is now 0.003% faster. You're welcome.",
    "99 little bugs in the code, 99 little bugs... patch one down, 127 bugs in the code",
    "git commit -m 'fixed it' (narrator: he didn't fix it)",
    "Documentation is like sex: when it's good, it's great. When it's bad, better than nothing.",
    "// TODO: write better code (added 3 years ago)",
    "Technical debt is only debt if you plan to pay it back",
    "Somewhere, a server is crying",
    "Your legacy code misses you",
    "Orphan packages have found a new home: /dev/null",
    "Your dependencies are all in place. For now.",
    "The kernel loves you. Probably.",
    "systemd: because init was just too simple",
    "Keep calm and pacman -Syu",
    "May your builds be fast and your dependencies resolved",
    "May your compilations be short and your logs empty",
    "Live, laugh, rm -rf (carefully)",
    "Stay hungry, stay foolish, stay updated",
    "Move fast and don't break things (for once)",
    "This script has done more for you today than your ex",
    "Updates complete. Now go mass effect, no bullshit.",
    "Your system is so clean it's almost suspicious",
    "Congrats, you've avoided dependency hell for another day",
    "All updated. Now you can procrastinate in peace.",
    "System maintained. Mass effect time, enough bullshit.",
    "Done. Now go touch grass or something.",
    "I'm sorry Dave, I'm afraid I can't let you skip updates",
    "With great power comes great pacman -Syu",
    "In case of fire: git commit, git push, leave building",
    "There is no spoon, but there is paru",
    "One does not simply mass update production and expect a miracle (and yet, you hope)",
    "Your packages are updated. Your life... that's another story.",
    "System clean, conscience... well, at least the system.",
    "rm -rf doubt/",
    "The only bug I can't fix is you",
    "Kernel panic avoided. Existential crisis in progress.",
];

const ES: [&str; 48] = [
    // De toda la vida
    "Como en ~ en ningún sitio",
    "sudo hazme un bocadillo",
    "En mi máquina funciona. Pues enviamos tu máquina.",
    "¿Has probado a apagar y volver a encender?",
    "127.0.0.1, dulce 127.0.0.1",
    "chmod 777 y a vivir (no, por favor)",
    // Arch
    "Uso Arch, por cierto",
    "¿Te he dicho ya que uso Arch? Es que hace cinco minutos que no lo digo.",
    "AUR: compilando desde tiempos inmemoriales",
    "Leer la wiki también cuenta como hacer deporte",
    "CachyOS: Arch, pero con prisa",
    "pacman -Syu: quien no arriesga, no reinicia",
    "Un día más sin romper nada. Que no se entere nadie.",
    "Tu sistema es ahora un 0,003 % más rápido. De nada.",
    "Rolling release: porque estarse quieto es de cobardes",
    // Programar
    "Hay dos cosas difíciles en informática: nombrar cosas, invalidar cachés y contar",
    "git commit -m 'ahora sí que sí'",
    "Lo que no está documentado es una sorpresa. Lo documentado, también.",
    "// TODO: arreglar esto (2019)",
    "No es un fallo, es folclore",
    "Funciona y no sé por qué. No lo toques.",
    "El viernes no se despliega. Se actualiza en casa, que es peor.",
    "Copiado de internet con mucho cariño",
    // Existencialismo informático
    "En algún lugar, un servidor llora",
    "Los paquetes huérfanos se han ido a un sitio mejor: /dev/null",
    "Todas tus dependencias están en orden. Las del sistema, digo.",
    "El kernel te quiere. A su manera.",
    "systemd: por si te sabía a poco",
    "Si un paquete se actualiza y nadie lee el registro, ¿hace ruido?",
    "La entropía siempre gana, pero hoy ha tenido que sudar",
    // Ánimos
    "Mantén la calma y pacman -Syu",
    "Que tus compilaciones sean cortas y tus registros, aburridos",
    "Vísteme despacio, que estoy compilando",
    "A quien madruga, el mirror le ayuda",
    "Más vale paquete en caché que ciento descargando",
    "Actualiza hoy lo que puedas romper mañana",
    "No hay mal que por un parche no venga",
    // Con conocimiento de causa
    "Esto ya está. Sal a que te dé el aire.",
    "Todo al día. Ya puedes procrastinar con la conciencia tranquila.",
    "Tu sistema está tan limpio que da hasta cosa",
    "Hoy he hecho yo más por tu equipo que tú en toda la semana",
    "Venga, a otra cosa. El sistema ya no es excusa.",
    // Citas casi exactas
    "Lo siento, Dave, me temo que no puedo saltarme las actualizaciones",
    "Un gran poder conlleva un gran pacman -Syu",
    "En caso de incendio: git commit, git push y a la calle",
    "En un lugar del disco, de cuyo inodo no quiero acordarme",
    // Humor negro
    "Paquetes actualizados. Lo de tu vida ya es otra incidencia.",
    "Pánico del kernel evitado. El tuyo va por su cuenta.",
];

pub fn pick(seed: u64) -> &'static str {
    let all: &[&str] = match lang() {
        Lang::En => &EN,
        Lang::Es => &ES,
    };
    all[(seed % all.len() as u64) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn no_phrase_repeats_or_overflows_a_small_terminal() {
        for all in [EN, ES] {
            assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
            assert!(all.iter().all(|p| p.chars().count() < 100));
        }
    }
}
