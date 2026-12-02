use super::{Catalog, CategoryTab};

#[derive(PartialEq, Eq)]
pub(in crate::ui) struct LibraryLocation {
    tab: CategoryTab,
    category: Option<(String, String)>,
    draft: String,
    query: String,
    album_list: bool,
    unscraped_only: bool,
    info_expanded: bool,
}

impl Catalog {
    pub(in crate::ui) fn location(&self) -> LibraryLocation {
        LibraryLocation {
            tab: self.tabs,
            category: self.category.clone(),
            draft: self.list_draft.clone(),
            query: self.list_query.clone(),
            album_list: self.album_list,
            unscraped_only: self.unscraped_only,
            info_expanded: self.info.expanded,
        }
    }

    pub(in crate::ui) fn restore_location(&mut self, location: LibraryLocation) {
        self.leave_tracks();
        self.leave_category_info();
        self.tabs = location.tab;
        self.category = location.category;
        self.list_draft = location.draft;
        self.list_query = location.query;
        self.album_list = location.album_list;
        self.unscraped_only = location.unscraped_only;
        self.select_categories();
        self.categories.resume(super::cache::MAX_AGE);
        if location.info_expanded {
            self.expand_category_info();
        }
    }
}
