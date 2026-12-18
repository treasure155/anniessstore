//! Business templates: starter categories, units, wording and optional sample
//! inventory. Templates only ever add data (existing SKUs and categories are
//! skipped), so applying one to a live database is safe.

use crate::{auth::{self, Role, Session}, db, excel, sales, AppState};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;

/// The supermarket demo: the price list supplied by the business (rice brands
/// by bag, half bag, quarter bag, custard, half custard and cup; noodles,
/// pasta and toothpaste by piece and carton; chicken by the kg). Items
/// without a selling price in it are not loaded.
pub const SUPERMARKET_PRICE_LIST: &[u8] = include_bytes!("../demo/supermarket-price-list.xlsx");
/// Items in that price list that have a selling price.
pub const SUPERMARKET_DEMO_ITEMS: usize = 11;

/// What a template loads, from least to most.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Level {
    /// Wording, categories, units and payment methods only.
    Categories,
    /// Plus the items with their units and prices; stock 0.
    Products,
    /// Plus opening stock for every item.
    Stock,
    /// Plus a few sample customers and sales, so every report shows figures.
    Complete,
}

impl Level {
    pub fn parse(s: &str) -> Result<Level, String> {
        match s {
            "categories" => Ok(Level::Categories),
            "products" => Ok(Level::Products),
            "stock" => Ok(Level::Stock),
            "complete" => Ok(Level::Complete),
            _ => Err("Choose what to load: categories, product list, items with stock, or the complete demo".into()),
        }
    }
}

/// (sku, name, category, kind, unit, price ₦, cost ₦, opening stock, reorder level)
type Sample = (&'static str, &'static str, &'static str, &'static str, &'static str, i64, i64, f64, f64);

pub struct Template {
    pub key: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub categories: &'static [&'static str],
    pub units: &'static [&'static str],
    pub extra_payment_methods: &'static [&'static str],
    /// (setting key, value)
    pub settings: &'static [(&'static str, &'static str)],
    pub samples: &'static [Sample],
}

const COMMON_UNITS: &[&str] = &["piece", "pack", "carton", "kg", "g", "litre", "bag", "crate", "dozen", "set", "service", "hour"];

pub const TEMPLATES: &[Template] = &[
    // Annies Cosmetics: the shop's own perfume list (categories only; the shop adds its items and prices).
    Template {
        key: "perfumes",
        name: "Annies Cosmetics",
        summary: "Perfumes, fragrances and men's clothing.",
        categories: &["Eau de Parfum (EDP)", "Eau de Toilette (EDT)", "Eau de Cologne", "Perfume Oil", "Arabic Perfumes", "Oud Perfumes", "Attar Perfumes",
                      "Roll-on Perfumes", "Pocket Perfumes", "Mini Perfumes", "Designer Perfumes", "Luxury Perfumes", "Unisex Perfumes", "Men's Perfumes",
                      "Women's Perfumes", "Body Spray", "Body Mist", "Body Splash", "Perfume Extract", "Perfume Concentrate", "Perfume Refill",
                      "Perfume Gift Sets", "Solid Perfumes", "Hair Perfumes", "Deodorant Perfumes", "Fragrance Oils", "Oud Oil", "Musk Oil",
                      "Perfume Samples", "Travel-size Perfumes",
                      "Male Trousers", "Male Singlet", "Male Boxers - Shorts", "Male T-shirt"],
        units: &["piece", "bottle", "jar", "tube", "ml", "cl", "g", "kg", "litre", "pack", "carton", "dozen", "set", "sachet", "pair"],
        extra_payment_methods: &[],
        settings: &[("label_item", "Product"), ("label_items", "Products"), ("receipt_title", "Sales receipt"), ("receipt_prefix", "ANC"), ("receipt_footer", "Thank you for your patronage.")],
        samples: &[],
    },
    Template {
        key: "general",
        name: "Any other business",
        summary: "A clean start for shops, boutiques, pharmacies, salons, phone accessories, building materials and more. You add your own items.",
        categories: &["General goods", "Services"],
        units: COMMON_UNITS,
        extra_payment_methods: &[],
        settings: &[("label_item", "Item"), ("label_items", "Items"), ("receipt_title", "Sales receipt"), ("receipt_prefix", "RCP"), ("receipt_footer", "Thank you for your patronage.")],
        samples: &[],
    },
    Template {
        key: "supermarket",
        name: "Supermarket / provision store",
        summary: "Groceries, rice by the bag, custard and cup, noodles, milk, toiletries and household items, sold by the piece, roll, pack, carton or half carton, with barcode scanning at the till.",
        categories: &["Rice and grains", "Spaghetti, noodles and pasta", "Milk, chocolate drinks and beverages", "Cooking oil, food products and condiments", "Cereals and breakfast",
                      "Toothpaste and oral care", "Tissue and sanitary products", "Detergents and cleaning", "Drinks and liquid products", "Soaps and personal care",
                      "Insecticides and household", "Other household items", "Chicken and fish"],
        units: &["piece", "sachet", "roll", "pack", "carton", "half carton", "dozen", "bottle", "can", "tin", "kg", "bag", "cup", "custard"],
        extra_payment_methods: &[],
        settings: &[("label_item", "Product"), ("label_items", "Products"), ("receipt_title", "Sales receipt"), ("receipt_prefix", "SPM"), ("receipt_footer", "Goods sold in good condition are not returnable. Thank you for shopping with us.")],
        // The demo items come from the supermarket price list (demo/supermarket-price-list.xlsx).
        samples: &[],
    },
    Template {
        key: "eatery",
        name: "Eatery / restaurant / canteen",
        summary: "Menu items sold by plate or portion, drinks, and kitchen ingredients you restock.",
        categories: &["Rice dishes", "Swallow & soups", "Proteins", "Sides & small chops", "Drinks", "Kitchen ingredients", "Packaging"],
        units: &["plate", "bowl", "portion", "wrap", "piece", "glass", "bottle", "can", "pack", "set", "trip", "kg", "bag", "litre", "keg", "paint", "tuber", "bunch", "basket", "carton", "cylinder"],
        extra_payment_methods: &[],
        settings: &[("label_item", "Menu item"), ("label_items", "Menu items"), ("receipt_title", "Order receipt"), ("receipt_prefix", "EAT"), ("receipt_footer", "Thank you for eating with us. Please come again.")],
        samples: &[
            ("EAT-001", "Jollof rice", "Rice dishes", "product", "plate", 1500, 700, 60.0, 10.0),
            ("EAT-002", "Fried rice", "Rice dishes", "product", "plate", 1700, 800, 50.0, 10.0),
            ("EAT-003", "White rice & stew", "Rice dishes", "product", "plate", 1300, 600, 50.0, 10.0),
            ("EAT-004", "Pounded yam & egusi soup", "Swallow & soups", "product", "plate", 2500, 1200, 30.0, 6.0),
            ("EAT-005", "Amala & ewedu (gbegiri)", "Swallow & soups", "product", "plate", 2000, 950, 30.0, 6.0),
            ("EAT-006", "Eba & okra soup", "Swallow & soups", "product", "plate", 1800, 850, 30.0, 6.0),
            ("EAT-007", "Goat meat pepper soup", "Swallow & soups", "product", "bowl", 3000, 1600, 20.0, 5.0),
            ("EAT-008", "Fried chicken (quarter)", "Proteins", "product", "portion", 2500, 1500, 40.0, 8.0),
            ("EAT-009", "Beef", "Proteins", "product", "piece", 500, 280, 100.0, 20.0),
            ("EAT-010", "Fish (titus, fried)", "Proteins", "product", "piece", 1500, 850, 40.0, 8.0),
            ("EAT-011", "Boiled egg", "Proteins", "product", "piece", 300, 170, 60.0, 12.0),
            ("EAT-012", "Fried plantain (dodo)", "Sides & small chops", "product", "portion", 500, 250, 50.0, 10.0),
            ("EAT-013", "Moi moi", "Sides & small chops", "product", "wrap", 600, 300, 40.0, 10.0),
            ("EAT-014", "Coleslaw", "Sides & small chops", "product", "portion", 500, 220, 30.0, 6.0),
            ("EAT-015", "Bottled water 75cl", "Drinks", "product", "bottle", 300, 200, 96.0, 24.0),
            ("EAT-016", "Soft drink 50cl", "Drinks", "product", "bottle", 500, 380, 96.0, 24.0),
            ("EAT-017", "Malt drink (can)", "Drinks", "product", "can", 700, 520, 48.0, 12.0),
            ("EAT-018", "Chapman (glass)", "Drinks", "product", "glass", 1500, 600, 30.0, 6.0),
            ("EAT-019", "Takeaway pack", "Packaging", "product", "piece", 200, 120, 200.0, 50.0),
            ("EAT-ING-01", "Rice (50kg bag)", "Kitchen ingredients", "material", "bag", 0, 74000, 4.0, 1.0),
            ("EAT-ING-02", "Vegetable oil (25L keg)", "Kitchen ingredients", "material", "keg", 0, 72000, 2.0, 1.0),
            ("EAT-ING-03", "Fresh tomatoes", "Kitchen ingredients", "material", "basket", 0, 35000, 2.0, 1.0),
            ("EAT-ING-04", "Onions", "Kitchen ingredients", "material", "bag", 0, 45000, 1.0, 1.0),
            ("EAT-ING-05", "Tatashe & rodo pepper", "Kitchen ingredients", "material", "basket", 0, 25000, 2.0, 1.0),
            ("EAT-ING-06", "Whole chicken", "Kitchen ingredients", "material", "kg", 0, 4500, 30.0, 10.0),
            ("EAT-ING-07", "Seasoning cubes (carton)", "Kitchen ingredients", "material", "carton", 0, 28000, 2.0, 1.0),
            ("EAT-ING-08", "Cooking gas (12.5kg refill)", "Kitchen ingredients", "material", "cylinder", 0, 15000, 2.0, 1.0),
            ("EAT-020", "Ofada rice & ayamase", "Rice dishes", "product", "plate", 2500, 1300, 30.0, 6.0),
            ("EAT-021", "Coconut rice", "Rice dishes", "product", "plate", 1800, 850, 30.0, 6.0),
            ("EAT-022", "Native (palm oil) jollof", "Rice dishes", "product", "plate", 1800, 850, 30.0, 6.0),
            ("EAT-023", "Beans porridge & plantain", "Rice dishes", "product", "plate", 1500, 700, 30.0, 6.0),
            ("EAT-024", "Semo & efo riro", "Swallow & soups", "product", "plate", 2000, 950, 30.0, 6.0),
            ("EAT-025", "Fufu & afang soup", "Swallow & soups", "product", "plate", 2500, 1250, 30.0, 6.0),
            ("EAT-026", "Eba & edikang ikong", "Swallow & soups", "product", "plate", 2500, 1300, 30.0, 6.0),
            ("EAT-027", "Pounded yam & ogbono", "Swallow & soups", "product", "plate", 2300, 1150, 30.0, 6.0),
            ("EAT-028", "Fisherman soup", "Swallow & soups", "product", "bowl", 5000, 3000, 15.0, 4.0),
            ("EAT-029", "Catfish pepper soup", "Swallow & soups", "product", "bowl", 4000, 2400, 15.0, 4.0),
            ("EAT-030", "Banga soup & starch", "Swallow & soups", "product", "plate", 2800, 1400, 20.0, 5.0),
            ("EAT-031", "Wheat & oha soup", "Swallow & soups", "product", "plate", 2300, 1150, 20.0, 5.0),
            ("EAT-032", "Goat meat (piece)", "Proteins", "product", "piece", 1000, 600, 80.0, 15.0),
            ("EAT-033", "Ponmo", "Proteins", "product", "piece", 300, 150, 80.0, 15.0),
            ("EAT-034", "Shaki (tripe)", "Proteins", "product", "piece", 400, 220, 80.0, 15.0),
            ("EAT-035", "Fried turkey", "Proteins", "product", "portion", 3500, 2200, 30.0, 6.0),
            ("EAT-036", "Grilled croaker fish", "Proteins", "product", "piece", 4500, 2800, 15.0, 4.0),
            ("EAT-037", "Peppered gizzard", "Proteins", "product", "portion", 1500, 800, 30.0, 6.0),
            ("EAT-038", "Small chops pack", "Sides & small chops", "product", "pack", 2500, 1300, 30.0, 6.0),
            ("EAT-039", "Meat pie", "Sides & small chops", "product", "piece", 800, 400, 40.0, 10.0),
            ("EAT-040", "Asun (spicy goat meat)", "Sides & small chops", "product", "portion", 3500, 2000, 20.0, 5.0),
            ("EAT-041", "Beef suya", "Sides & small chops", "product", "portion", 2000, 1100, 30.0, 6.0),
            ("EAT-042", "Fried yam & pepper sauce", "Sides & small chops", "product", "portion", 1200, 550, 30.0, 6.0),
            ("EAT-043", "Akara (5 balls)", "Sides & small chops", "product", "portion", 500, 220, 40.0, 10.0),
            ("EAT-044", "Vegetable salad", "Sides & small chops", "product", "portion", 1000, 500, 20.0, 5.0),
            ("EAT-045", "Chicken shawarma", "Sides & small chops", "product", "wrap", 3500, 2000, 30.0, 6.0),
            ("EAT-046", "Zobo 50cl", "Drinks", "product", "bottle", 700, 300, 40.0, 10.0),
            ("EAT-047", "Fresh orange juice", "Drinks", "product", "glass", 1500, 700, 20.0, 5.0),
            ("EAT-048", "Energy drink (can)", "Drinks", "product", "can", 900, 700, 48.0, 12.0),
            ("EAT-049", "Yoghurt drink 50cl", "Drinks", "product", "bottle", 900, 700, 30.0, 8.0),
            ("EAT-050", "Fruit smoothie", "Drinks", "product", "glass", 2500, 1200, 15.0, 4.0),
            ("EAT-051", "Small nylon bag", "Packaging", "product", "piece", 50, 20, 300.0, 50.0),
            ("EAT-052", "Takeaway cutlery set", "Packaging", "product", "set", 100, 50, 200.0, 50.0),
            ("EAT-053", "Delivery fee (within town)", "Packaging", "service", "trip", 1000, 0, 0.0, 0.0),
            ("EAT-ING-09", "Beans", "Kitchen ingredients", "material", "paint", 0, 7000, 4.0, 1.0),
            ("EAT-ING-10", "Yam tubers", "Kitchen ingredients", "material", "tuber", 0, 2200, 20.0, 5.0),
            ("EAT-ING-11", "Garri", "Kitchen ingredients", "material", "paint", 0, 3500, 4.0, 1.0),
            ("EAT-ING-12", "Semovita 10kg", "Kitchen ingredients", "material", "bag", 0, 17000, 2.0, 1.0),
            ("EAT-ING-13", "Ground egusi", "Kitchen ingredients", "material", "paint", 0, 6000, 3.0, 1.0),
            ("EAT-ING-14", "Palm oil (25L keg)", "Kitchen ingredients", "material", "keg", 0, 55000, 1.0, 1.0),
            ("EAT-ING-15", "Crayfish", "Kitchen ingredients", "material", "paint", 0, 8000, 2.0, 1.0),
            ("EAT-ING-16", "Stockfish", "Kitchen ingredients", "material", "kg", 0, 15000, 3.0, 1.0),
            ("EAT-ING-17", "Goat meat", "Kitchen ingredients", "material", "kg", 0, 9000, 15.0, 5.0),
            ("EAT-ING-18", "Beef", "Kitchen ingredients", "material", "kg", 0, 7500, 20.0, 5.0),
            ("EAT-ING-19", "Frozen fish (carton)", "Kitchen ingredients", "material", "carton", 0, 60000, 1.0, 1.0),
            ("EAT-ING-20", "Plantain", "Kitchen ingredients", "material", "bunch", 0, 6000, 5.0, 2.0),
        ],
    },
    Template {
        key: "dry_cleaning",
        name: "Dry cleaning / laundry",
        summary: "Priced garment services, collection dates and ready-for-pickup tracking, plus the cleaning supplies you stock.",
        categories: &["Washing & ironing", "Dry cleaning", "Native & traditional wear", "Household items", "Express service", "Supplies"],
        units: &["piece", "set", "pair", "item", "kg", "sqm", "load", "carton", "litre", "pack", "roll", "can"],
        extra_payment_methods: &[],
        settings: &[("label_item", "Service"), ("label_items", "Services"), ("receipt_title", "Laundry ticket"), ("receipt_prefix", "DRY"), ("track_collection", "1"), ("receipt_footer", "Please bring this ticket at pickup. Items not collected within 30 days may be disposed of.")],
        samples: &[
            ("DRY-001", "Shirt (wash & iron)", "Washing & ironing", "service", "piece", 700, 0, 0.0, 0.0),
            ("DRY-002", "Trouser (wash & iron)", "Washing & ironing", "service", "piece", 700, 0, 0.0, 0.0),
            ("DRY-003", "T-shirt / polo", "Washing & ironing", "service", "piece", 500, 0, 0.0, 0.0),
            ("DRY-004", "Gown / dress", "Washing & ironing", "service", "piece", 1200, 0, 0.0, 0.0),
            ("DRY-005", "Iron only", "Washing & ironing", "service", "piece", 300, 0, 0.0, 0.0),
            ("DRY-006", "Suit (2-piece)", "Dry cleaning", "service", "set", 3500, 0, 0.0, 0.0),
            ("DRY-007", "Suit (3-piece)", "Dry cleaning", "service", "set", 4500, 0, 0.0, 0.0),
            ("DRY-008", "Blazer / jacket", "Dry cleaning", "service", "piece", 2000, 0, 0.0, 0.0),
            ("DRY-009", "Wedding gown", "Dry cleaning", "service", "piece", 15000, 0, 0.0, 0.0),
            ("DRY-010", "Agbada (3-piece)", "Native & traditional wear", "service", "set", 5000, 0, 0.0, 0.0),
            ("DRY-011", "Senator / kaftan", "Native & traditional wear", "service", "set", 2000, 0, 0.0, 0.0),
            ("DRY-012", "Aso-oke / gele", "Native & traditional wear", "service", "piece", 2500, 0, 0.0, 0.0),
            ("DRY-013", "Bedsheet with pillowcases", "Household items", "service", "set", 2000, 0, 0.0, 0.0),
            ("DRY-014", "Duvet", "Household items", "service", "piece", 5000, 0, 0.0, 0.0),
            ("DRY-015", "Curtain (per panel)", "Household items", "service", "piece", 2500, 0, 0.0, 0.0),
            ("DRY-016", "Rug / small carpet", "Household items", "service", "piece", 6000, 0, 0.0, 0.0),
            ("DRY-017", "Express same-day surcharge", "Express service", "service", "order", 2000, 0, 0.0, 0.0),
            ("DRY-018", "Pickup & delivery", "Express service", "service", "trip", 1500, 0, 0.0, 0.0),
            ("DRY-SUP-01", "Laundry detergent (bag)", "Supplies", "material", "bag", 0, 18000, 4.0, 1.0),
            ("DRY-SUP-02", "Liquid starch", "Supplies", "material", "litre", 0, 2500, 10.0, 3.0),
            ("DRY-SUP-03", "Stain remover", "Supplies", "material", "bottle", 0, 4500, 6.0, 2.0),
            ("DRY-SUP-04", "Wire hangers", "Supplies", "material", "pack", 0, 6000, 5.0, 2.0),
            ("DRY-SUP-05", "Garment nylon covers", "Supplies", "material", "roll", 0, 9000, 3.0, 1.0),
            ("DRY-SUP-06", "Dry-cleaning solvent", "Supplies", "material", "litre", 0, 5500, 20.0, 5.0),
            ("DRY-019", "Jeans", "Washing & ironing", "service", "piece", 800, 0, 0.0, 0.0),
            ("DRY-020", "Shorts", "Washing & ironing", "service", "piece", 500, 0, 0.0, 0.0),
            ("DRY-021", "Skirt", "Washing & ironing", "service", "piece", 800, 0, 0.0, 0.0),
            ("DRY-022", "Blouse", "Washing & ironing", "service", "piece", 800, 0, 0.0, 0.0),
            ("DRY-023", "Singlet / underwear", "Washing & ironing", "service", "piece", 300, 0, 0.0, 0.0),
            ("DRY-024", "School uniform", "Washing & ironing", "service", "set", 1200, 0, 0.0, 0.0),
            ("DRY-025", "Children's clothes", "Washing & ironing", "service", "piece", 400, 0, 0.0, 0.0),
            ("DRY-026", "Towel", "Washing & ironing", "service", "piece", 600, 0, 0.0, 0.0),
            ("DRY-027", "Wash, dry & fold", "Washing & ironing", "service", "kg", 1500, 0, 0.0, 0.0),
            ("DRY-028", "Coat / overcoat", "Dry cleaning", "service", "piece", 3500, 0, 0.0, 0.0),
            ("DRY-029", "Waistcoat", "Dry cleaning", "service", "piece", 1200, 0, 0.0, 0.0),
            ("DRY-030", "Tie", "Dry cleaning", "service", "piece", 500, 0, 0.0, 0.0),
            ("DRY-031", "Evening gown", "Dry cleaning", "service", "piece", 6000, 0, 0.0, 0.0),
            ("DRY-032", "Leather jacket", "Dry cleaning", "service", "piece", 8000, 0, 0.0, 0.0),
            ("DRY-033", "Choir or clergy robe", "Dry cleaning", "service", "piece", 3000, 0, 0.0, 0.0),
            ("DRY-034", "Graduation gown", "Dry cleaning", "service", "piece", 3000, 0, 0.0, 0.0),
            ("DRY-035", "Iro & buba", "Native & traditional wear", "service", "set", 2500, 0, 0.0, 0.0),
            ("DRY-036", "George wrapper", "Native & traditional wear", "service", "piece", 3000, 0, 0.0, 0.0),
            ("DRY-037", "Isiagu / chieftaincy top", "Native & traditional wear", "service", "piece", 2500, 0, 0.0, 0.0),
            ("DRY-038", "Babariga (3-piece)", "Native & traditional wear", "service", "set", 6000, 0, 0.0, 0.0),
            ("DRY-039", "Lace outfit", "Native & traditional wear", "service", "set", 3500, 0, 0.0, 0.0),
            ("DRY-040", "Blanket", "Household items", "service", "piece", 4000, 0, 0.0, 0.0),
            ("DRY-041", "Pillow", "Household items", "service", "piece", 2000, 0, 0.0, 0.0),
            ("DRY-042", "Sofa or cushion cover", "Household items", "service", "piece", 1500, 0, 0.0, 0.0),
            ("DRY-043", "Table cloth", "Household items", "service", "piece", 1500, 0, 0.0, 0.0),
            ("DRY-044", "Large carpet (per square metre)", "Household items", "service", "sqm", 1500, 0, 0.0, 0.0),
            ("DRY-045", "Mosquito net", "Household items", "service", "piece", 1500, 0, 0.0, 0.0),
            ("DRY-046", "Stain removal treatment", "Express service", "service", "item", 1000, 0, 0.0, 0.0),
            ("DRY-047", "Extra starching", "Express service", "service", "item", 200, 0, 0.0, 0.0),
            ("DRY-048", "Shoe or sneaker cleaning", "Express service", "service", "pair", 2500, 0, 0.0, 0.0),
            ("DRY-049", "Bag cleaning", "Express service", "service", "item", 3000, 0, 0.0, 0.0),
            ("DRY-SUP-07", "Fabric softener", "Supplies", "material", "litre", 0, 3000, 10.0, 3.0),
            ("DRY-SUP-08", "Starch spray", "Supplies", "material", "can", 0, 2500, 10.0, 3.0),
            ("DRY-SUP-09", "Garment tags", "Supplies", "material", "pack", 0, 3000, 5.0, 2.0),
            ("DRY-SUP-10", "Branded carrier bags", "Supplies", "material", "pack", 0, 5000, 5.0, 2.0),
            ("DRY-SUP-11", "Bleach", "Supplies", "material", "litre", 0, 1300, 10.0, 3.0),
            ("DRY-SUP-12", "Diesel for generator", "Supplies", "material", "litre", 0, 1300, 50.0, 20.0),
            ("DRY-SUP-13", "Pressing cloth", "Supplies", "material", "piece", 0, 2000, 4.0, 1.0),
        ],
    },
    Template {
        key: "broiler_farm",
        name: "Broiler / poultry farm",
        summary: "Live birds, dressed chicken and parts sold by bird or by kilo, plus farm inputs like chicks, feed and vaccines. Prices can be adjusted at sale.",
        categories: &["Live birds", "Dressed chicken", "Chicken parts", "Eggs", "By-products", "Day-old chicks", "Feed", "Drugs & vaccines", "Farm supplies"],
        units: &["bird", "kg", "pack", "crate", "half crate", "bag", "piece", "vial", "sachet", "litre", "carton", "load", "trip"],
        extra_payment_methods: &[],
        settings: &[("label_item", "Item"), ("label_items", "Items"), ("label_customer", "Buyer"), ("receipt_title", "Farm sales receipt"), ("receipt_prefix", "FRM"), ("allow_price_override", "1"), ("receipt_footer", "Thank you for buying from our farm.")],
        samples: &[
            ("BRL-001", "Live broiler (2.0 to 2.5kg)", "Live birds", "product", "bird", 9500, 6800, 200.0, 20.0),
            ("BRL-002", "Live broiler (2.6 to 3.0kg)", "Live birds", "product", "bird", 11500, 8200, 150.0, 20.0),
            ("BRL-003", "Live broiler (above 3kg)", "Live birds", "product", "bird", 13500, 9600, 80.0, 10.0),
            ("BRL-004", "Spent layer (old layer)", "Live birds", "product", "bird", 7000, 0, 0.0, 0.0),
            ("BRL-005", "Dressed whole chicken", "Dressed chicken", "product", "kg", 5200, 3700, 120.0, 20.0),
            ("BRL-006", "Chicken laps", "Chicken parts", "product", "kg", 5800, 4100, 50.0, 10.0),
            ("BRL-007", "Chicken wings", "Chicken parts", "product", "kg", 5000, 3500, 40.0, 10.0),
            ("BRL-008", "Gizzard", "Chicken parts", "product", "kg", 4500, 3000, 30.0, 5.0),
            ("BRL-009", "Chicken feet & head", "Chicken parts", "product", "kg", 1800, 900, 30.0, 5.0),
            ("BRL-010", "Eggs (crate of 30)", "Eggs", "product", "crate", 5500, 4300, 30.0, 10.0),
            ("BRL-011", "Poultry manure", "By-products", "product", "bag", 1500, 0, 40.0, 0.0),
            ("BRL-012", "Empty feed bags", "By-products", "product", "piece", 150, 0, 100.0, 0.0),
            ("BRL-013", "Slaughter & dressing service", "By-products", "service", "bird", 700, 0, 0.0, 0.0),
            ("BRL-IN-01", "Day-old broiler chicks", "Day-old chicks", "material", "bird", 0, 1100, 0.0, 0.0),
            ("BRL-IN-02", "Broiler starter feed 25kg", "Feed", "material", "bag", 0, 21000, 20.0, 5.0),
            ("BRL-IN-03", "Broiler finisher feed 25kg", "Feed", "material", "bag", 0, 19500, 30.0, 8.0),
            ("BRL-IN-04", "Gumboro (IBD) vaccine 1000 doses", "Drugs & vaccines", "material", "vial", 0, 6500, 4.0, 1.0),
            ("BRL-IN-05", "Lasota (ND) vaccine 1000 doses", "Drugs & vaccines", "material", "vial", 0, 5000, 4.0, 1.0),
            ("BRL-IN-06", "Multivitamin / anti-stress", "Drugs & vaccines", "material", "sachet", 0, 2500, 10.0, 3.0),
            ("BRL-IN-07", "Coccidiostat", "Drugs & vaccines", "material", "sachet", 0, 3500, 6.0, 2.0),
            ("BRL-IN-08", "Wood shavings (litter)", "Farm supplies", "material", "bag", 0, 1500, 40.0, 10.0),
            ("BRL-IN-09", "Disinfectant", "Farm supplies", "material", "litre", 0, 4500, 10.0, 3.0),
            ("BRL-014", "Live broiler (1.5 to 2.0kg)", "Live birds", "product", "bird", 7500, 5500, 100.0, 20.0),
            ("BRL-015", "Cockerel (live)", "Live birds", "product", "bird", 12000, 8000, 40.0, 10.0),
            ("BRL-016", "Turkey (live, medium)", "Live birds", "product", "bird", 45000, 32000, 10.0, 3.0),
            ("BRL-017", "Noiler (live)", "Live birds", "product", "bird", 9000, 6500, 40.0, 10.0),
            ("BRL-018", "Dressed chicken (whole, per bird)", "Dressed chicken", "product", "bird", 11000, 8000, 60.0, 10.0),
            ("BRL-019", "Frozen dressed chicken (10kg carton)", "Dressed chicken", "product", "carton", 52000, 40000, 10.0, 3.0),
            ("BRL-020", "Smoked chicken", "Dressed chicken", "product", "bird", 13500, 9500, 20.0, 5.0),
            ("BRL-021", "Chicken breast", "Chicken parts", "product", "kg", 6500, 4600, 30.0, 8.0),
            ("BRL-022", "Drumsticks", "Chicken parts", "product", "kg", 6000, 4300, 30.0, 8.0),
            ("BRL-023", "Chicken back and neck", "Chicken parts", "product", "kg", 2500, 1500, 30.0, 8.0),
            ("BRL-024", "Chicken liver", "Chicken parts", "product", "kg", 4000, 2500, 15.0, 5.0),
            ("BRL-025", "Chicken cut in 8 (per bird)", "Chicken parts", "product", "bird", 11500, 8200, 20.0, 5.0),
            ("BRL-026", "Eggs (half crate of 15)", "Eggs", "product", "half crate", 2800, 2200, 20.0, 5.0),
            ("BRL-027", "Jumbo eggs (crate)", "Eggs", "product", "crate", 6500, 5100, 15.0, 5.0),
            ("BRL-028", "Cracked eggs (crate)", "Eggs", "product", "crate", 3500, 2500, 5.0, 0.0),
            ("BRL-029", "Poultry manure (truck load)", "By-products", "product", "load", 45000, 0, 2.0, 0.0),
            ("BRL-030", "Feathers", "By-products", "product", "bag", 500, 0, 20.0, 0.0),
            ("BRL-031", "Delivery within town", "By-products", "service", "trip", 2500, 0, 0.0, 0.0),
            ("BRL-032", "Defeathering only", "By-products", "service", "bird", 400, 0, 0.0, 0.0),
            ("BRL-033", "Day-old broiler chicks (resale)", "Day-old chicks", "product", "bird", 1300, 1100, 0.0, 0.0),
            ("BRL-IN-10", "Day-old layer chicks", "Day-old chicks", "material", "bird", 0, 1300, 0.0, 0.0),
            ("BRL-IN-11", "Day-old noiler chicks", "Day-old chicks", "material", "bird", 0, 700, 0.0, 0.0),
            ("BRL-IN-12", "Broiler super starter 25kg", "Feed", "material", "bag", 0, 23000, 10.0, 3.0),
            ("BRL-IN-13", "Maize for feed (100kg)", "Feed", "material", "bag", 0, 65000, 5.0, 2.0),
            ("BRL-IN-14", "Soybean meal 50kg", "Feed", "material", "bag", 0, 48000, 5.0, 2.0),
            ("BRL-IN-15", "Broiler premix 2.5kg", "Feed", "material", "sachet", 0, 9000, 6.0, 2.0),
            ("BRL-IN-16", "Fowl pox vaccine", "Drugs & vaccines", "material", "vial", 0, 5500, 3.0, 1.0),
            ("BRL-IN-17", "Oxytetracycline (antibiotic)", "Drugs & vaccines", "material", "sachet", 0, 3000, 6.0, 2.0),
            ("BRL-IN-18", "Dewormer", "Drugs & vaccines", "material", "sachet", 0, 2500, 6.0, 2.0),
            ("BRL-IN-19", "Glucose (anti-stress)", "Drugs & vaccines", "material", "pack", 0, 1500, 10.0, 3.0),
            ("BRL-IN-20", "Drinkers (4L)", "Farm supplies", "material", "piece", 0, 3500, 20.0, 5.0),
            ("BRL-IN-21", "Feeders (round)", "Farm supplies", "material", "piece", 0, 4500, 20.0, 5.0),
            ("BRL-IN-22", "Charcoal for brooding", "Farm supplies", "material", "bag", 0, 6000, 5.0, 2.0),
            ("BRL-IN-23", "Gas for brooding", "Farm supplies", "material", "kg", 0, 1200, 25.0, 10.0),
            ("BRL-IN-24", "Egg trays", "Farm supplies", "material", "piece", 0, 200, 100.0, 30.0),
            ("BRL-IN-25", "Diesel for generator", "Farm supplies", "material", "litre", 0, 1300, 50.0, 20.0),
            ("BRL-IN-26", "Lime for disinfection", "Farm supplies", "material", "bag", 0, 3000, 5.0, 2.0),
        ],
    },
    Template {
        key: "farm_produce",
        name: "Farm produce / market sales",
        summary: "Crops, tubers, fish and livestock sold by bag, basket, tuber or kilo, with negotiable prices for wholesale buyers.",
        categories: &["Tubers", "Grains & legumes", "Vegetables", "Fruits", "Fish", "Livestock", "Processed products", "Farm inputs"],
        units: &["tuber", "bag", "basket", "bunch", "kg", "paint", "mudu", "crate", "head", "piece", "cob", "keg", "bottle", "tonne"],
        extra_payment_methods: &[],
        settings: &[("label_item", "Produce"), ("label_items", "Produce"), ("label_customer", "Buyer"), ("receipt_title", "Farm sales receipt"), ("receipt_prefix", "FRM"), ("allow_price_override", "1"), ("receipt_footer", "Thank you for your patronage.")],
        samples: &[
            ("FPR-001", "Yam (big tuber)", "Tubers", "product", "tuber", 3500, 2200, 200.0, 30.0),
            ("FPR-002", "Yam (medium tuber)", "Tubers", "product", "tuber", 2200, 1400, 300.0, 40.0),
            ("FPR-003", "Cassava tubers", "Tubers", "product", "bag", 18000, 12000, 20.0, 5.0),
            ("FPR-004", "Sweet potatoes", "Tubers", "product", "basket", 12000, 8000, 10.0, 3.0),
            ("FPR-005", "Maize (dry, 100kg)", "Grains & legumes", "product", "bag", 65000, 52000, 15.0, 3.0),
            ("FPR-006", "Beans (oloyin)", "Grains & legumes", "product", "paint", 9000, 7000, 30.0, 5.0),
            ("FPR-007", "Fresh tomatoes", "Vegetables", "product", "basket", 40000, 30000, 10.0, 2.0),
            ("FPR-008", "Fresh pepper (rodo)", "Vegetables", "product", "basket", 30000, 22000, 8.0, 2.0),
            ("FPR-009", "Ugwu (pumpkin leaves)", "Vegetables", "product", "bunch", 500, 250, 100.0, 20.0),
            ("FPR-010", "Plantain", "Fruits", "product", "bunch", 6000, 4000, 40.0, 10.0),
            ("FPR-011", "Pineapple", "Fruits", "product", "piece", 1500, 900, 60.0, 10.0),
            ("FPR-012", "Catfish (table size)", "Fish", "product", "kg", 4500, 3200, 100.0, 20.0),
            ("FPR-013", "Smoked catfish", "Fish", "product", "kg", 12000, 8500, 20.0, 5.0),
            ("FPR-014", "Goat", "Livestock", "product", "head", 85000, 60000, 10.0, 2.0),
            ("FPR-IN-01", "NPK fertiliser 50kg", "Farm inputs", "material", "bag", 0, 42000, 10.0, 2.0),
            ("FPR-IN-02", "Fish feed 15kg", "Farm inputs", "material", "bag", 0, 24000, 15.0, 4.0),
            ("FPR-IN-03", "Herbicide", "Farm inputs", "material", "litre", 0, 7500, 10.0, 3.0),
            ("FPR-015", "Yam (small tuber)", "Tubers", "product", "tuber", 1200, 700, 300.0, 40.0),
            ("FPR-016", "Cocoyam", "Tubers", "product", "basket", 9000, 6000, 10.0, 3.0),
            ("FPR-017", "Water yam", "Tubers", "product", "tuber", 2500, 1500, 60.0, 10.0),
            ("FPR-018", "Irish potatoes (50kg)", "Tubers", "product", "bag", 60000, 45000, 5.0, 2.0),
            ("FPR-019", "Local rice paddy (100kg)", "Grains & legumes", "product", "bag", 70000, 55000, 8.0, 2.0),
            ("FPR-020", "Groundnut", "Grains & legumes", "product", "paint", 4500, 3300, 30.0, 5.0),
            ("FPR-021", "Soybeans (100kg)", "Grains & legumes", "product", "bag", 70000, 58000, 6.0, 2.0),
            ("FPR-022", "Millet (100kg)", "Grains & legumes", "product", "bag", 55000, 44000, 6.0, 2.0),
            ("FPR-023", "Egusi (melon seed)", "Grains & legumes", "product", "paint", 9000, 7000, 20.0, 5.0),
            ("FPR-024", "Garri (white, 50kg)", "Grains & legumes", "product", "bag", 45000, 36000, 10.0, 3.0),
            ("FPR-025", "Fresh corn", "Grains & legumes", "product", "cob", 300, 150, 200.0, 30.0),
            ("FPR-026", "Onions", "Vegetables", "product", "bag", 90000, 70000, 4.0, 1.0),
            ("FPR-027", "Okra", "Vegetables", "product", "basket", 15000, 10000, 6.0, 2.0),
            ("FPR-028", "Bitter leaf", "Vegetables", "product", "bunch", 500, 250, 60.0, 10.0),
            ("FPR-029", "Waterleaf", "Vegetables", "product", "bunch", 300, 150, 60.0, 10.0),
            ("FPR-030", "Scent leaf", "Vegetables", "product", "bunch", 300, 150, 60.0, 10.0),
            ("FPR-031", "Cucumber", "Vegetables", "product", "piece", 300, 150, 100.0, 20.0),
            ("FPR-032", "Cabbage", "Vegetables", "product", "head", 1500, 900, 40.0, 10.0),
            ("FPR-033", "Garden egg", "Vegetables", "product", "basket", 12000, 8000, 6.0, 2.0),
            ("FPR-034", "Carrot", "Vegetables", "product", "kg", 2000, 1300, 30.0, 8.0),
            ("FPR-035", "Watermelon", "Fruits", "product", "piece", 3500, 2000, 40.0, 10.0),
            ("FPR-036", "Oranges (bag of 100)", "Fruits", "product", "bag", 12000, 8000, 10.0, 3.0),
            ("FPR-037", "Pawpaw", "Fruits", "product", "piece", 1500, 800, 30.0, 8.0),
            ("FPR-038", "Banana", "Fruits", "product", "bunch", 3000, 1800, 30.0, 8.0),
            ("FPR-039", "Avocado", "Fruits", "product", "piece", 800, 450, 60.0, 10.0),
            ("FPR-040", "Mango", "Fruits", "product", "basket", 10000, 6500, 8.0, 2.0),
            ("FPR-041", "Catfish fingerlings", "Fish", "product", "piece", 50, 25, 2000.0, 300.0),
            ("FPR-042", "Catfish juveniles", "Fish", "product", "piece", 120, 70, 1000.0, 200.0),
            ("FPR-043", "Tilapia", "Fish", "product", "kg", 4000, 2800, 40.0, 10.0),
            ("FPR-044", "Dried catfish (big)", "Fish", "product", "piece", 6000, 4200, 20.0, 5.0),
            ("FPR-045", "Ram", "Livestock", "product", "head", 180000, 130000, 4.0, 1.0),
            ("FPR-046", "Pig (live)", "Livestock", "product", "head", 150000, 110000, 4.0, 1.0),
            ("FPR-047", "Rabbit (live)", "Livestock", "product", "head", 12000, 7500, 15.0, 4.0),
            ("FPR-048", "Giant snail", "Livestock", "product", "piece", 800, 450, 100.0, 20.0),
            ("FPR-049", "Honey (75cl)", "Processed products", "product", "bottle", 6000, 3500, 20.0, 5.0),
            ("FPR-050", "Palm oil (25L keg)", "Processed products", "product", "keg", 55000, 45000, 6.0, 2.0),
            ("FPR-051", "Plantain flour", "Processed products", "product", "kg", 3000, 1800, 20.0, 5.0),
            ("FPR-IN-04", "Seed yams", "Farm inputs", "material", "piece", 0, 500, 200.0, 50.0),
            ("FPR-IN-05", "Improved maize seed (10kg)", "Farm inputs", "material", "bag", 0, 18000, 4.0, 1.0),
            ("FPR-IN-06", "Urea fertiliser 50kg", "Farm inputs", "material", "bag", 0, 40000, 6.0, 2.0),
            ("FPR-IN-07", "Poultry manure", "Farm inputs", "material", "bag", 0, 1500, 30.0, 10.0),
            ("FPR-IN-08", "Pesticide", "Farm inputs", "material", "litre", 0, 9000, 6.0, 2.0),
            ("FPR-IN-09", "Jute sacks", "Farm inputs", "material", "piece", 0, 600, 100.0, 30.0),
            ("FPR-IN-10", "Diesel for pump", "Farm inputs", "material", "litre", 0, 1300, 50.0, 20.0),
        ],
    },
];

pub fn sample_count(t: &Template) -> usize { if t.key == "supermarket" { SUPERMARKET_DEMO_ITEMS } else { t.samples.len() } }

pub fn find(key: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.key == key)
}

/// Adds the template's categories, payment methods, wording and (optionally)
/// sample items with stock. Existing SKUs and categories are left untouched.
pub fn apply_template(conn: &Connection, key: &str, load_samples: bool, user_name: &str) -> Result<usize, String> {
    apply_level(conn, key, if load_samples { Level::Stock } else { Level::Categories }, user_name)
}

/// Loads a template up to `level` (sample sales for Complete are added by
/// `demo_sales`, which needs a signed-in user). Returns the items added.
pub fn apply_level(conn: &Connection, key: &str, level: Level, user_name: &str) -> Result<usize, String> {
    let t = find(key).ok_or("Unknown business type")?;
    let load_samples = level != Level::Categories;
    let with_stock = matches!(level, Level::Stock | Level::Complete);
    db::set_setting(conn, "business_type", t.key)?;
    for (k, v) in t.settings {
        db::set_setting(conn, k, v)?;
    }
    for (i, name) in t.categories.iter().enumerate() {
        conn.execute("INSERT OR IGNORE INTO categories(name,sort_order) VALUES(?1,?2)", params![name, i as i64 + 1]).map_err(|e| e.to_string())?;
    }
    for name in t.extra_payment_methods {
        conn.execute("INSERT OR IGNORE INTO payment_methods(name,sort_order) VALUES(?1,99)", [name]).map_err(|e| e.to_string())?;
    }
    let mut added = 0;
    if load_samples && t.key == "supermarket" {
        let opts = excel::ImportOptions { existing: "skip".into(), opening_stock: with_stock, file_name: "Supermarket demo price list".into() };
        added = excel::import_count(conn, SUPERMARKET_PRICE_LIST, &opts, user_name)?;
    } else if load_samples {
        for (sku, name, category, kind, unit, price, cost, stock, reorder) in t.samples {
            let exists: Option<i64> = conn.query_row("SELECT id FROM products WHERE sku=?1", [sku], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
            if exists.is_some() { continue; }
            let category_id: Option<i64> = conn.query_row("SELECT id FROM categories WHERE name=?1", [category], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
            let track = if *kind == "service" { 0 } else { 1 };
            let stock = if track == 1 && with_stock { *stock } else { 0.0 };
            conn.execute(
                "INSERT INTO products(sku,name,category_id,kind,unit,selling_price_kobo,cost_price_kobo,track_stock,stock_qty,reorder_level) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![sku, name, category_id, kind, unit, price * 100, cost * 100, track, stock, reorder],
            )
            .map_err(|e| e.to_string())?;
            let id = conn.last_insert_rowid();
            if stock > 0.0 {
                conn.execute(
                    "INSERT INTO stock_movements(product_id,movement_type,quantity_delta,unit_cost_kobo,note,user_name) VALUES(?1,'opening',?2,?3,'Opening stock (sample data)',?4)",
                    params![id, stock, cost * 100, user_name],
                )
                .map_err(|e| e.to_string())?;
            }
            added += 1;
        }
        if added > 0 { sample_extras(conn, t.key)?; }
    }
    // Switch on the screens this kind of business needs. Never switches anything off.
    match t.key {
        "broiler_farm" => db::set_setting(conn, "feature_flocks", "1")?,
        "eatery" => db::set_setting(conn, "feature_recipes", "1")?,
        _ => {}
    }
    Ok(added)
}

/// v2 extras for the sample data: carton and wholesale prices, expiry
/// tracking and example recipes, so new users see each feature working.
fn sample_extras(conn: &Connection, key: &str) -> Result<(), String> {
    let exec = |sql: &str| conn.execute_batch(sql).map_err(|e| e.to_string());
    match key {
        "eatery" => {
            // Cooked-to-order meals: no plate count; the ingredients come out of kitchen stock instead.
            let recipes: &[(&str, &[(&str, f64)])] = &[
                ("EAT-001", &[("EAT-ING-01", 0.004), ("EAT-ING-02", 0.0008), ("EAT-ING-03", 0.01), ("EAT-ING-07", 0.002)]),
                ("EAT-002", &[("EAT-ING-01", 0.004), ("EAT-ING-02", 0.001), ("EAT-ING-07", 0.002)]),
                ("EAT-008", &[("EAT-ING-06", 0.35), ("EAT-ING-02", 0.0006)]),
            ];
            for (meal, lines) in recipes {
                let Some(mid): Option<i64> = conn.query_row("SELECT id FROM products WHERE sku=?1", [meal], |r| r.get(0)).optional().map_err(|e| e.to_string())? else { continue };
                for (ing, qty) in *lines {
                    if let Some(iid) = conn.query_row("SELECT id FROM products WHERE sku=?1", [ing], |r| r.get::<_, i64>(0)).optional().map_err(|e| e.to_string())? {
                        conn.execute("INSERT OR IGNORE INTO recipe_items(product_id,material_id,quantity) VALUES(?1,?2,?3)", params![mid, iid, qty]).map_err(|e| e.to_string())?;
                    }
                }
                conn.execute("UPDATE products SET track_stock=0,stock_qty=0,reorder_level=0 WHERE id=?1", [mid]).map_err(|e| e.to_string())?;
                conn.execute("DELETE FROM stock_movements WHERE product_id=?1 AND movement_type='opening'", [mid]).map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        "broiler_farm" | "farm_produce" => exec("UPDATE products SET track_expiry=1 WHERE kind='material' AND (name LIKE '%vaccine%' OR name LIKE '%medic%' OR name LIKE '%antibiotic%' OR name LIKE '%vitamin%');"),
        _ => Ok(()),
    }
}

// ------------------------------------------------------------------ commands

/// Complete demo: a few walk-in customers buying from the demo items, made
/// through the normal sale code so stock, profit and reports all agree.
/// Only runs when the business has no sales yet.
pub fn demo_sales(tx: &Transaction<'_>, cashier: &Session) -> Result<usize, String> {
    let sales_so_far: i64 = tx.query_row("SELECT COUNT(*) FROM receipts", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    if sales_so_far > 0 { return Ok(0); }
    let method: String = tx.query_row("SELECT name FROM payment_methods ORDER BY sort_order, id LIMIT 1", [], |r| r.get(0)).optional().map_err(|e| e.to_string())?.unwrap_or_else(|| "Cash".into());
    // In-stock items that sell, each with its smallest selling unit (a cup of rice, a piece of noodles).
    let mut stmt = tx.prepare("SELECT p.id, p.stock_qty,
            (SELECT u.id FROM product_units u WHERE u.product_id=p.id AND u.active=1 ORDER BY u.factor LIMIT 1),
            (SELECT u.factor FROM product_units u WHERE u.product_id=p.id AND u.active=1 ORDER BY u.factor LIMIT 1)
         FROM products p WHERE p.active=1 AND p.kind='product' AND p.track_stock=1 AND p.stock_qty>0 AND p.selling_price_kobo>0 ORDER BY p.id LIMIT 8").map_err(|e| e.to_string())?;
    let items: Vec<(i64, f64, Option<i64>, Option<f64>)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(|e| e.to_string())?
        .collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    drop(stmt);
    if items.is_empty() { return Ok(0); }
    let customers = ["Mrs Bassey", "Mr Okon", "Walk-in customer", "Aniekan"];
    let mut made = 0;
    for (n, who) in customers.iter().enumerate() {
        let mut lines = Vec::new();
        for (k, (id, stock, uid, factor)) in items.iter().enumerate().filter(|(k, _)| k % customers.len() == n || (k + 1) % customers.len() == n) {
            // Sell one of the smaller unit when there is room in stock, else one base unit.
            let (unit_id, qty) = match (uid, factor) { (Some(u), Some(f)) if *f <= *stock / 4.0 && *f <= 19.0 => (Some(*u), 1.0), _ => (None, if k % 2 == 0 { 2.0 } else { 1.0 }) };
            if qty > stock / 4.0 && unit_id.is_none() { continue; }
            lines.push(sales::SaleItemInput { product_id: *id, quantity: qty, unit_price_kobo: None, sell_as: None, unit_id });
        }
        if lines.is_empty() { continue; }
        // Price the lines through the sale itself: pay the exact total.
        let total = sales::quote_total(tx, &lines)?;
        let input = sales::CreateReceiptInput { customer_id: None, customer_name: Some((*who).into()), customer_phone: None, customer_email: None, discount_kobo: 0,
            note: Some("Sample sale (demo)".into()), collection_date: None, items: lines, payments: vec![sales::PaymentInput { method: method.clone(), amount_kobo: total, reference: None }], held_sale_id: None };
        sales::create_receipt_tx(tx, input, cashier)?;
        made += 1;
    }
    Ok(made)
}

#[derive(Serialize)]
pub struct TemplateInfo {
    key: &'static str,
    name: &'static str,
    summary: &'static str,
    categories: Vec<&'static str>,
    units: Vec<&'static str>,
    sample_count: usize,
}

#[tauri::command]
pub fn list_templates() -> Vec<TemplateInfo> {
    TEMPLATES
        .iter()
        .map(|t| TemplateInfo { key: t.key, name: t.name, summary: t.summary, categories: t.categories.to_vec(), units: t.units.to_vec(), sample_count: sample_count(t) })
        .collect()
}

#[tauri::command]
pub fn apply_business_template(state: tauri::State<'_, AppState>, session_token: String, key: String, load_samples: bool, level: Option<String>) -> Result<usize, String> {
    let me = auth::require(&state, &session_token, Role::Owner)?;
    let level = match level { Some(l) => Level::parse(&l)?, None => if load_samples { Level::Stock } else { Level::Categories } };
    let mut conn = state.db()?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let added = apply_level(&tx, &key, level, &me.display_name())?;
    if level == Level::Complete { demo_sales(&tx, &me)?; }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_applies_and_is_idempotent() {
        for t in TEMPLATES {
            let conn = db::test_conn();
            let first = apply_template(&conn, t.key, true, "Test").unwrap();
            assert_eq!(first, sample_count(t), "template {}", t.key);
            if !matches!(t.key, "general" | "supermarket" | "perfumes") { assert!(t.samples.len() >= 50, "template {} has only {} items", t.key, t.samples.len()); }
            let skus: std::collections::HashSet<_> = t.samples.iter().map(|x| x.0).collect();
            assert_eq!(skus.len(), t.samples.len(), "duplicate codes in {}", t.key);
            assert_eq!(apply_template(&conn, t.key, true, "Test").unwrap(), 0);
            // Every sample landed in a declared category.
            let orphans: i64 = conn.query_row("SELECT COUNT(*) FROM products WHERE category_id IS NULL", [], |r| r.get(0)).unwrap();
            assert_eq!(orphans, 0, "template {} has samples in undeclared categories", t.key);
        }
    }

    #[test]
    fn annies_perfume_categories_only() {
        let conn = db::test_conn();
        assert_eq!(apply_template(&conn, "perfumes", true, "Test").unwrap(), 0);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM products"), 0);
        let cats: Vec<String> = { let mut st = conn.prepare("SELECT name FROM categories").unwrap(); st.query_map([], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect() };
        for c in ["Eau de Parfum (EDP)", "Oud Perfumes", "Men's Perfumes", "Perfume Gift Sets", "Travel-size Perfumes"] { assert!(cats.iter().any(|x| x == c), "missing {c}"); }
        assert!(cats.len() >= 30);
        assert_eq!(TEMPLATES.iter().find(|t| t.key == "perfumes").unwrap().categories.len(), 34);
    }

    fn stock(conn: &Connection, name: &str) -> f64 { conn.query_row("SELECT stock_qty FROM products WHERE name=?1", [name], |r| r.get(0)).unwrap() }
    fn price(conn: &Connection, name: &str) -> (i64, i64, String) { conn.query_row("SELECT selling_price_kobo,cost_price_kobo,unit FROM products WHERE name=?1", [name], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap() }
    fn unit_list(conn: &Connection, name: &str) -> Vec<(String, f64, i64)> {
        let mut st = conn.prepare("SELECT u.name,u.factor,u.price_kobo FROM product_units u JOIN products p ON p.id=u.product_id WHERE p.name=?1 AND u.active=1 ORDER BY u.factor").unwrap();
        st.query_map([name], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(|x| x.unwrap()).collect()
    }
    fn count(conn: &Connection, sql: &str) -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap() }

    #[test]
    fn supermarket_levels_load_the_price_list() {
        // Categories only: no items.
        let conn = db::test_conn();
        assert_eq!(apply_level(&conn, "supermarket", Level::Categories, "T").unwrap(), 0);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM products"), 0);
        assert!(count(&conn, "SELECT COUNT(*) FROM categories WHERE name='Rice and grains'") == 1);

        // Product list: every priced item with its units, no stock.
        let conn = db::test_conn();
        assert_eq!(apply_level(&conn, "supermarket", Level::Products, "T").unwrap(), SUPERMARKET_DEMO_ITEMS);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM products WHERE stock_qty<>0"), 0);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM stock_movements"), 0);

        // Items with stock: exactly what the price list says.
        let conn = db::test_conn();
        assert_eq!(apply_level(&conn, "supermarket", Level::Stock, "T").unwrap(), SUPERMARKET_DEMO_ITEMS);
        assert_eq!(stock(&conn, "Mango Rice"), 8.0 * 228.0);
        assert_eq!(stock(&conn, "Red Bull"), 5.0 * 228.0);
        assert_eq!(stock(&conn, "Chicken"), 60.0);
        let (p, c, u) = price(&conn, "Mango Rice");
        assert_eq!((p, u.as_str()), (50_000, "cup"));
        assert_eq!(c, (8_200_000f64 / 228.0).round() as i64, "cost per cup from ₦82,000 a bag");
        assert_eq!(unit_list(&conn, "Mango Rice"), vec![
            ("half custard".into(), 9.5, 350_000), ("custard".into(), 19.0, 700_000), ("quarter bag".into(), 57.0, 2_100_000),
            ("half bag".into(), 114.0, 4_200_000), ("bag".into(), 228.0, 8_400_000)]);
        // Chicken: ₦42,000 for 60 kg = ₦700 a kg, sold at ₦6,000 a kg.
        assert_eq!(price(&conn, "Chicken"), (600_000, 70_000, "kg".into()));
        // Colgate Charcoal Pack: cost is per piece.
        assert_eq!(price(&conn, "Colgate Charcoal Pack"), (150_000, 131_670, "piece".into()));
        // Indomie: carton size not given yet, so it sells by the piece and the carton cost is not guessed.
        assert_eq!(price(&conn, "Indomie Super pack"), (40_000, 0, "piece".into()));
        assert!(unit_list(&conn, "Indomie Super pack").is_empty());
        // Unpriced names (Garri Mix, Fish…) are not loaded.
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM products WHERE name IN ('Garri Mix','Fish')"), 0);
        // Applying again adds nothing.
        assert_eq!(apply_level(&conn, "supermarket", Level::Stock, "T").unwrap(), 0);
    }

    #[test]
    fn complete_demo_adds_sales_that_match_stock() {
        let mut conn = db::test_conn();
        conn.execute("INSERT INTO users(username,password_hash,role) VALUES('o','x','owner')", []).unwrap();
        let me = Session { user_id: 1, username: "o".into(), full_name: "Owner".into(), role: Role::Owner, last_seen: std::time::Instant::now() };
        let tx = conn.transaction().unwrap();
        apply_level(&tx, "supermarket", Level::Complete, "Owner").unwrap();
        let before: f64 = tx.query_row("SELECT SUM(stock_qty) FROM products", [], |r| r.get(0)).unwrap();
        let made = demo_sales(&tx, &me).unwrap();
        assert!(made >= 3, "{made} sample sales");
        let after: f64 = tx.query_row("SELECT SUM(stock_qty) FROM products", [], |r| r.get(0)).unwrap();
        let sold: f64 = tx.query_row("SELECT SUM(base_quantity) FROM receipt_items", [], |r| r.get(0)).unwrap();
        assert!((before - after - sold).abs() < 1e-6, "stock went down by exactly what was sold");
        // Paid in full, no credit.
        assert_eq!(tx.query_row::<i64, _, _>("SELECT COUNT(*) FROM receipts WHERE balance_kobo<>0", [], |r| r.get(0)).unwrap_or(0), 0);
        // Only once.
        assert_eq!(demo_sales(&tx, &me).unwrap(), 0);
        tx.commit().unwrap();
    }

    #[test]
    fn other_templates_have_all_levels() {
        let conn = db::test_conn();
        let n = apply_level(&conn, "eatery", Level::Products, "T").unwrap();
        assert!(n > 0);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM stock_movements WHERE movement_type='opening'"), 0);
    }
}
