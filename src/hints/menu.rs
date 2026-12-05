//! Holds the hint dropdown menus and the logic for reading hints in.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::{AdjustmentExt, BoxExt, OrientableExt, WidgetExt};
use relm4::{ComponentParts, ComponentSender, RelmWidgetExt, SimpleComponent, gtk};

use crate::utils::read_toml;

const MENU_MAX_HEIGHT: i32 = 200;
const SELECTED_CLASS: &str = "hint-selected";
const NESTED_INDENT: i32 = 15;

struct HintTable {
    name: String,
    hints: Vec<String>,
    children: Vec<HintTable>,
}

pub struct HintMenu {
    expanders: Vec<gtk::Expander>,
    root: gtk::ScrolledWindow,
    list: gtk::Box,
    selected: Rc<RefCell<Option<gtk::Label>>>,
}

#[derive(Debug)]
pub enum HintMenuMsg {
    HintClicked(String),
    HintActivated(String),
    ExpandAll,
    /// Rebuilds the menu from the hints file.
    Reload,
}

#[derive(Debug)]
pub enum HintMenuOutput {
    HintSelected(String),
    HintActivated(String),
}

#[relm4::component(pub)]
impl SimpleComponent for HintMenu {
    type Init = ();

    type Input = HintMenuMsg;
    type Output = HintMenuOutput;

    view! {
        gtk::ScrolledWindow {
            set_hexpand: true,
            set_propagate_natural_height: true,
            set_max_content_height: MENU_MAX_HEIGHT,

            #[local_ref]
            list -> gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_spacing: 5,
                set_margin_all: 5,
            }
        }
    }

    fn init(
        _init: Self::Init,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let mut model = HintMenu {
            expanders: Vec::new(),
            root: root.clone(),
            list: gtk::Box::default(),
            selected: Rc::default(),
        };

        let list = &model.list;
        let widgets = view_output!();

        model.fill(&sender);

        ComponentParts { model, widgets }
    }

    fn update(&mut self, msg: Self::Input, sender: ComponentSender<Self>) {
        match msg {
            HintMenuMsg::HintClicked(value) => {
                let _ = sender.output(HintMenuOutput::HintSelected(value));
            }
            HintMenuMsg::HintActivated(value) => {
                let _ = sender.output(HintMenuOutput::HintActivated(value));
            }
            HintMenuMsg::ExpandAll => {
                for expander in &self.expanders {
                    expander.set_expanded(true);
                }
                if let Some(label) = self.selected.take() {
                    label.remove_css_class(SELECTED_CLASS);
                }
                // scroll hint menu back to top
                self.root.vadjustment().set_value(0.0);
            }
            HintMenuMsg::Reload => {
                while let Some(child) = self.list.first_child() {
                    self.list.remove(&child);
                }
                self.expanders.clear();
                self.selected.take();
                self.fill(&sender);
                self.root.vadjustment().set_value(0.0);
            }
        }
    }
}

impl HintMenu {
    fn fill(&mut self, sender: &ComponentSender<Self>) {
        for table in load_hint_tables() {
            let expander = self.build_expander(table, sender);
            self.list.append(&expander);
        }
    }

    fn build_expander(
        &mut self,
        table: HintTable,
        sender: &ComponentSender<Self>,
    ) -> gtk::Expander {
        let expander = gtk::Expander::new(Some(&table.name));
        expander.set_expanded(true);
        self.expanders.push(expander.clone());

        let hints_box = gtk::Box::new(gtk::Orientation::Vertical, 5);
        for hint in table.hints {
            let label = gtk::Label::new(Some(&format!("• {hint}")));
            label.set_halign(gtk::Align::Start);

            let click = gtk::GestureClick::new();
            let input_sender = sender.input_sender().clone();
            let selected = self.selected.clone();
            let this = label.clone();
            click.connect_pressed(move |_, n_press, _, _| {
                if n_press == 1 {
                    if let Some(previous) = selected.replace(Some(this.clone())) {
                        previous.remove_css_class(SELECTED_CLASS);
                    }
                    this.add_css_class(SELECTED_CLASS);
                    input_sender.emit(HintMenuMsg::HintClicked(hint.clone()));
                } else if n_press == 2 {
                    input_sender.emit(HintMenuMsg::HintActivated(hint.clone()));
                }
            });
            label.add_controller(click);

            hints_box.append(&label);
        }
        for child in table.children {
            let child = self.build_expander(child, sender);
            child.set_margin_start(NESTED_INDENT);
            hints_box.append(&child);
        }
        expander.set_child(Some(&hints_box));

        expander
    }
}

fn load_hint_tables() -> Vec<HintTable> {
    let Some(path) = super::path() else {
        return Vec::new();
    };

    parse_tables(&read_toml(path))
}

/// Every sub-table becomes a dropdown, so `[split_1.split_2.395]` nests as deep as it is written.
/// A table shows up where its key first appears in the file.
fn parse_tables(root: &toml::Table) -> Vec<HintTable> {
    root.iter()
        .filter_map(|(key, value)| Some(parse_table(key, value.as_table()?)))
        .collect()
}

fn parse_table(key: &str, table: &toml::Table) -> HintTable {
    let text = |field| table.get(field).and_then(|v| v.as_str()).unwrap_or("");
    let box_name = text("box_name");
    let box_contents = text("box_contents");

    let name = if !is_split(key) {
        format!("{box_name}({key}): {box_contents}")
    } else if box_name.is_empty() {
        key.to_string()
    } else if box_contents.is_empty() {
        box_name.to_string()
    } else {
        format!("{box_name}: {box_contents}")
    };

    let hints = table
        .iter()
        .filter(|(key, _)| *key != "box_name" && *key != "box_contents")
        .filter_map(|(_, value)| value.as_str().map(str::to_string))
        .collect();

    HintTable {
        name,
        hints,
        children: parse_tables(table),
    }
}

/// Splits group boxes that can be opened in any order: `split_` followed by a number.
fn is_split(key: &str) -> bool {
    key.strip_prefix("split_")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(src: &str) -> Vec<HintTable> {
        parse_tables(&src.parse().unwrap())
    }

    fn names(tables: &[HintTable]) -> Vec<&str> {
        tables.iter().map(|t| t.name.as_str()).collect()
    }

    #[test]
    fn split_sits_where_it_first_appears() {
        let tables = parse(
            r#"
            [212]
            box_name = "Yellow"
            box_contents = "Key"
            hint_1 = "a"

            [split_1.395]
            box_name = "Ornament"
            box_contents = "Sock"
            hint_1 = "b"

            [after]
            box_name = "After"

            [split_1.071]
            box_name = "Bow"
            box_contents = "Note"
            "#,
        );

        assert_eq!(
            names(&tables),
            ["Yellow(212): Key", "split_1", "After(after): "]
        );
        assert!(tables[1].hints.is_empty());
        assert_eq!(
            names(&tables[1].children),
            ["Ornament(395): Sock", "Bow(071): Note"]
        );
        assert_eq!(tables[1].children[0].hints, ["b"]);
    }

    #[test]
    fn splits_nest_and_take_a_label() {
        let tables = parse(
            r#"
            [split_1]
            box_name = "Any order"
            hint_1 = "open them all"

            [split_1.split_2]
            box_name = "Inner"
            box_contents = "deeper"

            [split_1.split_2.STAR]
            box_name = "Blue"
            box_contents = "Note"
            hint_1 = "squeeze"
            "#,
        );

        let outer = &tables[0];
        assert_eq!(outer.name, "Any order");
        assert_eq!(outer.hints, ["open them all"]);

        let inner = &outer.children[0];
        assert_eq!(inner.name, "Inner: deeper");
        assert_eq!(names(&inner.children), ["Blue(STAR): Note"]);
        assert_eq!(inner.children[0].hints, ["squeeze"]);
    }

    #[test]
    fn grinch_room_has_its_split() {
        let tables = parse(include_str!("../../rooms/grinch/hints.toml"));
        let split = tables
            .iter()
            .find(|t| t.name.starts_with("These can"))
            .unwrap();
        assert_eq!(split.children.len(), 3);
    }

    #[test]
    fn only_numbered_keys_are_splits() {
        assert!(is_split("split_1"));
        assert!(is_split("split_42"));
        assert!(!is_split("split_"));
        assert!(!is_split("split_a"));
        assert!(!is_split("splits"));
    }
}
