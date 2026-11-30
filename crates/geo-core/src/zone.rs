//! Zone jouée : une zone de l'atlas, ou plusieurs du même niveau combinées (des continents
//! entiers, ou des sous-zones d'un même continent).

use crate::world::{Lang, RegionKind, Text, World};

/// Séparateur des identifiants (et des noms) dans une combinaison.
const SEP: char = '+';

/// Au-delà de cette largeur (degrés de longitude), une combinaison est cadrée comme le monde.
const MAX_SPAN: f32 = 300.0;

/// Zone d'un quiz. Une zone seule reprend tel quel l'identifiant, le nom, les lieux et le
/// cadrage de sa zone d'atlas : la progression qui y est rangée reste la même.
#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    /// Zones de l'atlas (index dans `regions`), dans l'ordre de l'atlas ; une seule si la zone
    /// n'est pas combinée.
    pub regions: Vec<usize>,
    /// Identifiant de la série (parties, record, minuteur) : celui de la zone, ou ceux des
    /// zones combinées joints par « + ».
    pub id: String,
    pub name: Text,
    /// Lieux de la zone (index dans `countries`), sans doublon.
    pub members: Vec<usize>,
    /// Méridien central de la projection.
    pub center: f32,
    /// Cadrage [lon_min, lat_min, lon_max, lat_max].
    pub view: [f32; 4],
}

impl Zone {
    /// La zone d'atlas, si la zone n'est pas une combinaison.
    pub fn single(&self) -> Option<usize> {
        match self.regions[..] {
            [region] => Some(region),
            _ => None,
        }
    }
}

impl World {
    /// Zone formée de ces zones de l'atlas (au moins une). Une combinaison qui a exactement les
    /// lieux de son continent ou du monde se joue comme cette zone et en partage la série
    /// (toutes les régions de la Métropole : « Métropole ») ; ses zones restent cochées.
    pub fn zone(&self, regions: &[usize]) -> Zone {
        let mut regions = regions.to_vec();
        regions.sort_unstable();
        regions.dedup();
        assert!(!regions.is_empty(), "zone vide");
        let mut members = Vec::new();
        let mut seen = vec![false; self.countries.len()];
        for &r in &regions {
            for &c in &self.regions[r].members {
                if !std::mem::replace(&mut seen[c], true) {
                    members.push(c);
                }
            }
        }
        // Seuls le continent des sous-zones et le monde peuvent la remplacer : des régions qui
        // feraient par hasard une dizaine de « Par numéro » restent des régions.
        let covers = |r: usize| {
            let r = &self.regions[r];
            r.members.len() == members.len() && r.members.iter().all(|&c| seen[c])
        };
        let same = match regions[..] {
            [single] => Some(single),
            _ => self
                .open_continent(&regions)
                .into_iter()
                .chain([0])
                .find(|&r| covers(r)),
        };
        if let Some(same) = same {
            let r = &self.regions[same];
            return Zone {
                regions,
                id: r.id.clone(),
                name: r.name.clone(),
                members: r.members.clone(),
                center: r.center,
                view: r.view,
            };
        }
        let id = regions
            .iter()
            .map(|&r| self.regions[r].id.as_str())
            .collect::<Vec<_>>()
            .join(&SEP.to_string());
        let name = Text(
            Lang::ALL
                .iter()
                .map(|&lang| {
                    regions
                        .iter()
                        .map(|&r| self.regions[r].name.get(lang))
                        .collect::<Vec<_>>()
                        .join(" + ")
                })
                .collect(),
        );
        let views: Vec<[f32; 4]> = regions.iter().map(|&r| self.regions[r].view).collect();
        let (center, view) = match span(&views) {
            Some((lon0, lon1)) => ((lon0 + lon1) / 2.0, [lon0, 0.0, lon1, 0.0]),
            None => {
                let world = &self.regions[0];
                (world.center, world.view)
            }
        };
        let lat0 = views.iter().map(|v| v[1]).fold(f32::MAX, f32::min);
        let lat1 = views.iter().map(|v| v[3]).fold(f32::MIN, f32::max);
        Zone {
            regions,
            id,
            name,
            members,
            center,
            view: [view[0], lat0, view[2], lat1],
        }
    }

    /// Zone d'un identifiant de série (celui d'une zone, ou une combinaison « a+b »).
    pub fn zone_by_id(&self, id: &str) -> Option<Zone> {
        let regions = id
            .split(SEP)
            .map(|part| self.region(part))
            .collect::<Option<Vec<usize>>>()?;
        Some(self.zone(&regions))
    }

    /// La zone peut entrer dans une combinaison : un continent qui ne couvre pas tout le quiz,
    /// une sous-zone ou un groupe. Le monde et « Par numéro » se choisissent seuls.
    pub fn combinable(&self, region: usize) -> bool {
        let r = &self.regions[region];
        match r.kind {
            RegionKind::World => false,
            RegionKind::Continent => r.members.len() < self.regions[0].members.len(),
            RegionKind::Sub | RegionKind::Group => r.parent.is_some(),
        }
    }

    /// Continent dont la rangée de sous-zones est ouverte : le continent choisi seul, ou celui
    /// des sous-zones choisies. Aucun pour le monde ou une combinaison de continents.
    pub fn open_continent(&self, regions: &[usize]) -> Option<usize> {
        let first = &self.regions[*regions.first()?];
        match first.kind {
            RegionKind::World => None,
            RegionKind::Continent => (regions.len() == 1).then_some(regions[0]),
            RegionKind::Sub | RegionKind::Group => {
                let parent = first.parent?;
                regions
                    .iter()
                    .all(|&r| self.is_sub_of(r, parent))
                    .then_some(parent)
            }
        }
    }

    /// Sélection après avoir coché ou décoché `clicked` (mode « Combiner » ou Ctrl+clic).
    /// Les zones restent du même niveau : cocher un continent prend les continents choisis ou
    /// ouverts en entier ; cocher une sous-zone depuis un continent entier ou les sous-zones
    /// d'un autre continent repart de celle-ci. Une sélection n'est jamais vide. Une zone qui
    /// ne se combine pas est choisie seule.
    pub fn toggle_zone(&self, current: &[usize], clicked: usize) -> Vec<usize> {
        if !self.combinable(clicked) {
            return vec![clicked];
        }
        let mut base: Vec<usize> = match self.regions[clicked].kind {
            RegionKind::Continent => {
                if current
                    .iter()
                    .all(|&r| self.regions[r].kind == RegionKind::Continent)
                {
                    current.to_vec()
                } else {
                    self.open_continent(current).into_iter().collect()
                }
            }
            _ => {
                let parent = self.regions[clicked].parent;
                // Depuis « Toute la zone » ou une autre zone : on part de la sous-zone cliquée.
                if parent.is_some_and(|p| current.iter().all(|&r| self.is_sub_of(r, p))) {
                    current.to_vec()
                } else {
                    Vec::new()
                }
            }
        };
        match base.iter().position(|&r| r == clicked) {
            Some(i) => {
                base.remove(i);
            }
            None => base.push(clicked),
        }
        if base.is_empty() {
            base.push(clicked);
        }
        self.zone(&base).regions
    }

    /// Partie d'une combinaison de sous-zones qui contient ce lieu (la première dans l'ordre
    /// de l'atlas), pour en faire un groupe dans les listes ; aucune pour une zone seule ou
    /// des continents (leurs lieux se rangent par sous-région).
    pub fn part_of(&self, zone: &Zone, place: usize) -> Option<usize> {
        let subs = zone.regions.len() > 1
            && zone
                .regions
                .iter()
                .all(|&r| matches!(self.regions[r].kind, RegionKind::Sub | RegionKind::Group));
        if !subs {
            return None;
        }
        zone.regions
            .iter()
            .copied()
            .find(|&r| self.regions[r].members.contains(&place))
    }

    fn is_sub_of(&self, region: usize, continent: usize) -> bool {
        let r = &self.regions[region];
        matches!(r.kind, RegionKind::Sub | RegionKind::Group) && r.parent == Some(continent)
    }
}

/// Plus petit arc de longitude qui contient ces cadrages, `None` s'il est trop large.
/// Il commence forcément au début de l'un d'eux : on les essaie tous.
fn span(views: &[[f32; 4]]) -> Option<(f32, f32)> {
    let arcs: Vec<(f32, f32)> = views
        .iter()
        .map(|v| ((v[0] + 180.0).rem_euclid(360.0) - 180.0, v[2] - v[0]))
        .collect();
    arcs.iter()
        .map(|&(start, _)| {
            let end = arcs
                .iter()
                .map(|&(a, width)| if a < start { a + 360.0 } else { a } + width)
                .fold(start, f32::max);
            (start, end)
        })
        .min_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
        .filter(|(start, end)| end - start <= MAX_SPAN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Region;

    fn region(
        id: &str,
        kind: RegionKind,
        parent: Option<usize>,
        members: &[usize],
        view: [f32; 4],
    ) -> Region {
        Region {
            id: id.into(),
            name: Text::new(id.to_uppercase(), id),
            kind,
            parent,
            members: members.to_vec(),
            center: (view[0] + view[2]) / 2.0,
            view,
            hidden: false,
        }
    }

    /// 0 monde ; 1 métropole (2 nord, 3 sud, 4 ouest) ; 5 outre-mer (6 îles) ; 7 par numéro
    /// (8 groupe 0-2) ; 9 groupe « ue » dans la métropole, à cheval sur nord et sud.
    fn atlas() -> World {
        let mut w = crate::testing::world_with(&[
            ("A", &[]),
            ("B", &[]),
            ("C", &[]),
            ("D", &[]),
            ("E", &[]),
            ("F", &[]),
        ]);
        use RegionKind::*;
        w.regions = vec![
            region(
                "monde",
                World,
                None,
                &[0, 1, 2, 3, 4, 5],
                [-170.0, -50.0, 190.0, 80.0],
            ),
            region(
                "metropole",
                Continent,
                None,
                &[0, 1, 2, 3, 4],
                [-5.0, 40.0, 10.0, 52.0],
            ),
            region("nord", Sub, Some(1), &[0, 1], [0.0, 48.0, 8.0, 52.0]),
            region("sud", Sub, Some(1), &[2, 3], [-2.0, 42.0, 8.0, 46.0]),
            region("ouest", Sub, Some(1), &[4], [-5.0, 44.0, 0.0, 49.0]),
            region(
                "outremer",
                Continent,
                None,
                &[5],
                [150.0, -25.0, 170.0, -15.0],
            ),
            region("iles", Sub, Some(5), &[5], [150.0, -25.0, 170.0, -15.0]),
            region(
                "par-numero",
                Continent,
                None,
                &[0, 1, 2, 3, 4, 5],
                [-170.0, -50.0, 190.0, 80.0],
            ),
            region("num-0", Group, Some(7), &[0, 1, 2], [-2.0, 42.0, 8.0, 52.0]),
            region("ue", Group, Some(1), &[1, 2], [-2.0, 42.0, 8.0, 52.0]),
        ];
        w
    }

    #[test]
    fn single_zone_keeps_its_identity() {
        let w = atlas();
        let zone = w.zone(&[3]);
        let sud = &w.regions[3];
        assert_eq!(zone.regions, [3]);
        assert_eq!(zone.single(), Some(3));
        assert_eq!(zone.id, "sud");
        assert_eq!(zone.name, sud.name);
        assert_eq!(zone.members, sud.members);
        assert_eq!((zone.center, zone.view), (sud.center, sud.view));
    }

    #[test]
    fn combination_is_canonical() {
        let w = atlas();
        let zone = w.zone(&[9, 2, 9]);
        assert_eq!(zone.regions, [2, 9]);
        assert_eq!(zone.single(), None);
        assert_eq!(zone.id, "nord+ue");
        assert_eq!(zone.name.get(Lang::Fr), "NORD + UE");
        assert_eq!(zone.name.get(Lang::En), "nord + ue");
        assert_eq!(zone.members, [0, 1, 2]);
        assert_eq!(w.zone(&[2, 9]), zone);
        assert_eq!(zone.view, [-2.0, 42.0, 8.0, 52.0]);
        assert_eq!(zone.center, 3.0);
    }

    #[test]
    fn combination_equal_to_a_zone_plays_as_it() {
        let w = atlas();
        // Toutes les sous-zones de la métropole : la série de la métropole, coches gardées.
        let zone = w.zone(&[2, 3, 4]);
        assert_eq!(zone.regions, [2, 3, 4]);
        assert_eq!(zone.single(), None);
        assert_eq!(zone.id, "metropole");
        assert_eq!(zone.members, w.regions[1].members);
        assert_eq!(zone.view, w.regions[1].view);
        // Métropole + outre-mer : le quiz entier (le monde, avant « Par numéro »).
        assert_eq!(w.zone(&[1, 5]).id, "monde");
    }

    #[test]
    fn combination_never_becomes_a_zone_of_another_branch() {
        let w = atlas();
        // Nord + sud = A, B, C, D ; « num-0 » (A, B, C) n'est pas concerné, ni « ue ».
        let mut w2 = atlas();
        w2.regions[8].members = vec![0, 1, 2, 3];
        assert_eq!(w2.zone(&[2, 3]).id, "nord+sud");
        assert_eq!(w.zone(&[2, 3]).id, "nord+sud");
    }

    #[test]
    fn places_are_listed_under_their_part() {
        let w = atlas();
        let zone = w.zone(&[3, 8]);
        // C est dans « sud » et dans « num-0 » : la première dans l'ordre de l'atlas.
        assert_eq!(w.part_of(&zone, 2), Some(3));
        assert_eq!(w.part_of(&zone, 0), Some(8));
        assert_eq!(w.part_of(&w.zone(&[3]), 2), None);
    }

    #[test]
    fn zone_by_id_reads_combinations() {
        let w = atlas();
        assert_eq!(w.zone_by_id("sud").unwrap().regions, [3]);
        assert_eq!(w.zone_by_id("ue+nord").unwrap().id, "nord+ue");
        assert!(w.zone_by_id("nord+atlantide").is_none());
        assert!(w.zone_by_id("").is_none());
    }

    #[test]
    fn only_partial_zones_combine() {
        let w = atlas();
        assert!(!w.combinable(0), "monde");
        assert!(!w.combinable(7), "par numéro couvre tout le quiz");
        assert!(w.combinable(1) && w.combinable(2) && w.combinable(8));
        assert_eq!(w.toggle_zone(&[2], 0), [0]);
        assert_eq!(w.toggle_zone(&[2], 7), [7]);
    }

    #[test]
    fn toggling_sub_zones() {
        let w = atlas();
        assert_eq!(w.toggle_zone(&[2], 3), [2, 3]);
        assert_eq!(w.toggle_zone(&[2, 3], 2), [3]);
        // Jamais vide.
        assert_eq!(w.toggle_zone(&[3], 3), [3]);
        // Dernière sous-zone cochée : elles restent cochées (la série est celle de la
        // métropole), et on peut en décocher une en gardant les autres.
        assert_eq!(w.toggle_zone(&[2, 3], 4), [2, 3, 4]);
        assert_eq!(w.toggle_zone(&[2, 3, 4], 3), [2, 4]);
        // Depuis « Toute la zone », la sous-zone cliquée seule.
        assert_eq!(w.toggle_zone(&[1], 3), [3]);
        // Une sous-zone d'un autre continent repart d'elle-même.
        assert_eq!(w.toggle_zone(&[2, 3], 6), [6]);
        // Depuis le monde aussi.
        assert_eq!(w.toggle_zone(&[0], 3), [3]);
        assert_eq!(w.open_continent(&[2, 3]), Some(1));
        assert_eq!(w.open_continent(&[1]), Some(1));
        assert_eq!(w.open_continent(&[0]), None);
    }

    #[test]
    fn toggling_continents_takes_them_whole() {
        let w = atlas();
        let mut big = atlas();
        // Un troisième continent, pour qu'une paire ne fasse pas tout le quiz.
        // Un lieu hors de tout continent : les trois ensemble ne font pas le quiz entier.
        big.countries.push(big.countries[0].clone());
        big.countries.push(big.countries[0].clone());
        big.regions[0].members.extend([6, 7]);
        big.regions[7].members.extend([6, 7]);
        big.regions.push(region(
            "antarctique",
            RegionKind::Continent,
            None,
            &[6],
            [-180.0, -90.0, 180.0, -60.0],
        ));
        // Sous-zones de la métropole + outre-mer : les deux continents entiers.
        assert_eq!(big.toggle_zone(&[2, 3], 5), [1, 5]);
        assert_eq!(big.toggle_zone(&[1, 5], 10), [1, 5, 10]);
        assert_eq!(big.toggle_zone(&[1, 5], 1), [5]);
        // Décocher le continent ouvert de ses sous-zones : le continent seul, jamais vide.
        assert_eq!(big.toggle_zone(&[2, 3], 1), [1]);
        assert_eq!(big.open_continent(&[1, 5]), None);
        // Les deux seuls continents du quiz : la série du monde, coches gardées.
        assert_eq!(w.toggle_zone(&[1], 5), [1, 5]);
        assert_eq!(w.zone(&[1, 5]).id, "monde");
    }

    #[test]
    fn framing_crosses_the_antimeridian() {
        // Océanie au-delà de 180° et îles à l'ouest de -170° : un arc continu, pas le tour.
        let views = [[110.0, -48.0, 205.0, 16.0], [-175.0, -20.0, -150.0, -10.0]];
        assert_eq!(span(&views), Some((110.0, 210.0)));
        // Europe et Afrique : l'union simple.
        let views = [[-25.0, 34.0, 45.0, 71.0], [-26.0, -36.0, 60.0, 38.0]];
        assert_eq!(span(&views), Some((-26.0, 60.0)));
        // Atlantique et Pacifique : trop large, cadrage du monde.
        let views = [[-100.0, -62.0, 45.0, 78.0], [95.0, -50.0, 205.0, 66.0]];
        assert_eq!(span(&views), None);
        let mut w = atlas();
        w.regions[2].view = [-100.0, -62.0, 45.0, 78.0];
        w.regions[3].view = [95.0, -50.0, 205.0, 66.0];
        let zone = w.zone(&[2, 3]);
        assert_eq!(zone.center, w.regions[0].center);
        assert_eq!(zone.view, [-170.0, -62.0, 190.0, 78.0]);
    }
}
